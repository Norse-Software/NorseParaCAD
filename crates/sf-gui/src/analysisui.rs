//! The Stress check window (F17.2): the indicative stress check of the part in front. The
//! window chooses the material, adds supports and loads on the faces selected in the 3D view,
//! runs `analysis.check` and paints the safety factor over the body from green through yellow to
//! red, with a scale in the window. Everything it does is an `analysis.*` command, the same an
//! agent gives; nothing is worked out here except the colour of a safety factor.
//!
//! Every result is indicative, not a certification: the window says so at the top, and the
//! tooltips of the button and of Run say so too.
//!
//! F17.3: the body of a part with several (`body` of `analysis.check`), the beam options (axis,
//! buckling end factor K, simple or clamped ends: `analysis.set_options`) and Save report
//! (`analysis.report`: a text file and a PNG, at the place the file dialog gives).
//!
//! F17.5: the method (auto, beam or finite elements: `method` of `analysis.set_options`), the
//! finite element result (von Mises stress at the nodes, deflection, mesh) and a marker at the
//! largest deflection beside the one at the smallest safety factor. The check runs on the
//! session's thread, so the window goes on drawing while the part is meshed and solved.
//!
//! F17.6: "All bodies together" in the Body list (`all_bodies` of `analysis.check` and
//! `analysis.report`) and the Contact list (`contact` of `analysis.set_options`: bonded or
//! frictionless), shown when the part has more than one body. Second part: a material per body
//! (`analysis.set_body_material`, one list per body) and, for a frictionless contact, the gap
//! that may close (`contact_gap`) and the weak springs that hold a body sideways
//! (`contact_stabilise`, the Hold sideways box). Third part: the Friction contact, with its
//! coefficient (`contact_friction`) in a small field on the Contact row.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_core::model::DocKind;

use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "stress_window";

/// How wide the inside of the Stress check window is.
pub const WIDTH: f32 = 380.0;

/// About how tall the window is when it opens (before it has been measured): where it opens.
const WINDOW_GUESS: f32 = 560.0;

/// In a room less tall than this the purpose line under the title gives way to the fields.
const COMPACT_BELOW: f32 = 420.0;

/// What every result is, word for word as the commands say it.
pub const DISCLAIMER: &str = "Indicative result, not a certification";

/// The hint in the empty Element size field.
pub const MESH_HINT: &str = "automatic";

/// The kinds of support: what the person reads and the word the command takes.
pub const SUPPORTS: &[(&str, &str)] = &[("Fixed", "fixed"), ("Pinned", "pinned")];

/// The kinds of load: what the person reads, the word the command takes, and the unit of its
/// size (none for gravity).
pub const LOADS: &[(&str, &str, &str)] = &[
    ("Force", "force", "N"),
    ("Pressure", "pressure", "MPa"),
    ("Moment", "moment", "N mm"),
    ("Gravity", "gravity", ""),
];

/// The directions a force, a moment or gravity can take.
pub const DIRECTIONS: &[(&str, [f64; 3])] = &[
    ("-Z (down)", [0.0, 0.0, -1.0]),
    ("+Z (up)", [0.0, 0.0, 1.0]),
    ("-X", [-1.0, 0.0, 0.0]),
    ("+X", [1.0, 0.0, 0.0]),
    ("-Y", [0.0, -1.0, 0.0]),
    ("+Y", [0.0, 1.0, 0.0]),
];

/// The beam axis: the part's long axis, or X, Y or Z.
pub const AXES: &[(&str, Option<[f64; 3]>)] = &[
    ("Auto", None),
    ("X", Some([1.0, 0.0, 0.0])),
    ("Y", Some([0.0, 1.0, 0.0])),
    ("Z", Some([0.0, 0.0, 1.0])),
];

/// The buckling end factor K: the one that follows the case, or one of the standard four.
pub const K_FACTORS: &[(&str, Option<f64>)] = &[
    ("Auto", None),
    ("Pinned-pinned (K = 1.0)", Some(1.0)),
    ("Cantilever (K = 2.0)", Some(2.0)),
    ("Fixed-fixed (K = 0.5)", Some(0.5)),
    ("Fixed-pinned (K = 0.7)", Some(0.7)),
];

/// How a beam on two supports is held: what the person reads and the word the command takes.
pub const TWO_SUPPORTS: &[(&str, &str)] = &[
    ("Simply supported", "simple"),
    ("Clamped-clamped", "clamped"),
];

/// How the check is worked out (F17.5): what the person reads and the word the command takes.
pub const METHODS: &[(&str, &str)] = &[
    ("Auto", "auto"),
    ("Beam (hand-book)", "beam"),
    ("Finite elements", "fem"),
];

/// The entry of the Body list that checks all the bodies together (F17.6).
pub const ALL_BODIES: &str = "All bodies together";

/// How touching bodies are joined (F17.6): what the person reads and the word the command takes.
pub const CONTACTS: &[(&str, &str)] = &[
    ("Bonded", "bonded"),
    ("Frictionless", "frictionless"),
    ("Friction", "friction"),
];

/// The friction coefficient a friction contact takes when the setup gives none (as
/// `sf_analysis::setup::DEFAULT_FRICTION`).
pub const DEFAULT_FRICTION: f64 = 0.3;

/// The friction field typed in the window: a number from 0 to 2 (an empty field is the
/// default, 0.3), or the words that say what to type.
pub fn parse_friction(text: &str) -> Result<f64, String> {
    let t = text.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(DEFAULT_FRICTION);
    }
    match t.parse::<f64>() {
        Ok(mu) if mu.is_finite() && (0.0..=2.0).contains(&mu) => Ok(mu),
        _ => Err("Friction: type a coefficient from 0 to 2, or leave it empty for 0.3.".to_owned()),
    }
}

/// The friction field as the setup holds it: the coefficient, or empty for the default.
pub fn friction_text_of(setup: &Value) -> String {
    match setup["options"]["contact_friction"].as_f64() {
        Some(mu) => {
            let t = sig(mu, 3);
            if t.contains('.') {
                t.trim_end_matches('0').trim_end_matches('.').to_owned()
            } else {
                t
            }
        }
        None => String::new(),
    }
}

/// The name of the contact the setup has now.
pub fn contact_name(options: &Value) -> &'static str {
    let word = options["contact"].as_str().unwrap_or("bonded");
    CONTACTS
        .iter()
        .find(|(_, w)| *w == word)
        .map_or(CONTACTS[0].0, |(n, _)| n)
}

/// The line of a check of all the bodies together: the contact and, per pair of touching
/// bodies, the area and the force through the joint.
pub fn contact_line(r: &Value) -> Option<String> {
    let c = &r["contact"];
    let kind = c["kind"].as_str()?;
    let pairs: Vec<String> = c["pairs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let f = &p["force_n"];
            let len = (0..3)
                .map(|k| f[k].as_f64().unwrap_or(0.0).powi(2))
                .sum::<f64>()
                .sqrt();
            let gap = match p["gap_closed"].as_bool() {
                Some(true) => ", gap closed",
                Some(false) => ", gap open",
                None => "",
            };
            let grip = match (p["sticking_points"].as_u64(), p["slipping_points"].as_u64()) {
                (Some(stick), Some(slip)) => format!(", {stick} stick, {slip} slip"),
                _ => String::new(),
            };
            format!(
                "{} and {}: {:.0} mm2, {} N{gap}{grip}",
                p["bodies"][0].as_str().unwrap_or("?"),
                p["bodies"][1].as_str().unwrap_or("?"),
                p["area_mm2"].as_f64().unwrap_or(0.0),
                sig(len, 3)
            )
        })
        .collect();
    Some(if pairs.is_empty() {
        format!("Contact {kind}: no bodies touch.")
    } else {
        format!("Contact {kind}: {}.", pairs.join("; "))
    })
}

/// The name of the method the setup has now.
pub fn method_name(options: &Value) -> &'static str {
    let word = options["method"].as_str().unwrap_or("auto");
    METHODS
        .iter()
        .find(|(_, w)| *w == word)
        .map_or(METHODS[0].0, |(n, _)| n)
}

/// What the window says under the disclaimer about how the check is worked out.
pub fn method_words(word: &str) -> &'static str {
    match word {
        "beam" => {
            "Hand-book beam theory on a simplified model of the part, not a finite element analysis."
        }
        "fem" => {
            "Linear finite element analysis on a mesh of the part (10-node tetrahedra; needs the mesher)."
        }
        _ => {
            "Beam theory for a long, slender part; finite elements for any other part when the mesher is there."
        }
    }
}

/// A number with `digits` significant digits and no exponent (`0.0002` gives `0.000200`), so a
/// small deflection is not shown as `0.000`. The same as the commands' reports use.
pub fn sig(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() {
            "?".to_owned()
        } else {
            format!("{x}")
        };
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let magnitude = x.abs().log10().floor() as i32;
    let places = (digits as i32 - 1 - magnitude).clamp(0, 12) as usize;
    format!("{x:.places$}")
}

/// The words of the largest-deflection marker: `max deflection 0.762 mm`.
pub fn max_deflection_label(mm: f64) -> String {
    format!("max deflection {} mm", sig(mm, 3))
}

/// What the status line says for an answer without a reliable value.
pub const NO_RELIABLE_VALUE: &str =
    "No reliable value: the body is not slender and the finite element analysis could not be made";

/// Whether an answer has no reliable value (the body is not slender and the finite element
/// analysis could not be made): the window shows the words, no numbers and no colour map.
pub fn no_reliable_value(r: &Value) -> bool {
    r["status"] == "no_reliable_value" || r["reliable"] == json!(false)
}

/// The element size typed in the window: `Ok(None)` for an empty field (automatic), `Ok(Some)`
/// for a number from 0.1 to 1000 mm, else the words that say what to type.
pub fn parse_element_size(text: &str) -> Result<Option<f64>, String> {
    let t = text.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    match t.parse::<f64>() {
        Ok(h) if h.is_finite() && (0.1..=1000.0).contains(&h) => Ok(Some(h)),
        _ => Err(
            "Element size: type a number of mm from 0.1 to 1000, or leave it empty for automatic."
                .to_owned(),
        ),
    }
}

/// The gap field typed in the window: `Ok(0.0)` for an empty field (only touching faces), else a
/// number of mm from 0 to 50, or the words that say what to type.
pub fn parse_contact_gap(text: &str) -> Result<f64, String> {
    let t = text.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(0.0);
    }
    match t.parse::<f64>() {
        Ok(g) if g.is_finite() && (0.0..=50.0).contains(&g) => Ok(g),
        _ => Err(
            "Gap: type a number of mm from 0 to 50, or leave it empty for touching faces only."
                .to_owned(),
        ),
    }
}

/// The gap field as the setup holds it: the gap in mm, or empty for none.
pub fn gap_text_of(setup: &Value) -> String {
    match setup["options"]["contact_gap"].as_f64() {
        Some(g) => {
            let t = sig(g, 4);
            if t.contains('.') {
                t.trim_end_matches('0').trim_end_matches('.').to_owned()
            } else {
                t
            }
        }
        None => String::new(),
    }
}

/// The words of a body's entry in its material list: its own material, or the check's with
/// "(as the part)" after it.
pub fn body_material_text(setup: &Value, body: &str) -> String {
    let row = setup["body_materials_used"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["name"] == json!(body));
    match row {
        Some(b) if b["own_material"].is_string() => {
            b["own_material"].as_str().unwrap_or("?").to_owned()
        }
        Some(b) => format!(
            "{} (as the part)",
            b["material_used"].as_str().unwrap_or("(choose one)")
        ),
        None => "(as the part)".to_owned(),
    }
}

/// The entry of a body's material list that goes back to the check's material.
pub const SAME_AS_PART: &str = "Same as the part";

/// The node limit of the finite element mesh when the setup gives none.
pub const DEFAULT_NODE_LIMIT: u64 = 100_000;

/// The node limits the Stress check window offers (`node_limit` of `analysis.set_options`).
pub const NODE_LIMITS: &[u64] = &[100_000, 150_000, 200_000, 300_000];

/// The line under the node limit when it is above the default.
pub const NODE_LIMIT_WARNING: &str = "More nodes need more memory and time: about 8 GB and 35 s at 190000 nodes, 15 GB and 2 minutes at 285000 (development machine).";

/// The node limit the setup holds (the default when it holds none).
pub fn node_limit_of(setup: &Value) -> u64 {
    setup["options"]["node_limit"]
        .as_u64()
        .unwrap_or(DEFAULT_NODE_LIMIT)
}

/// A node limit as the window writes it.
pub fn node_limit_text(n: u64) -> String {
    if n == DEFAULT_NODE_LIMIT {
        format!("{n} (default)")
    } else {
        n.to_string()
    }
}

/// The element size field as the setup holds it: the size in mm, or empty for automatic.
pub fn mesh_text_of(setup: &Value) -> String {
    match setup["options"]["mesh_size"].as_f64() {
        Some(h) => {
            let t = sig(h, 4);
            if t.contains('.') {
                t.trim_end_matches('0').trim_end_matches('.').to_owned()
            } else {
                t
            }
        }
        None => String::new(),
    }
}

/// Where the text of a marker goes: right of the point and below it, or, when that would run
/// past `right` (the right edge of the view, or of the window over it), left of the point.
pub fn label_anchor(p: Pos2, width: f32, right: f32) -> (Pos2, egui::Align2) {
    if p.x + 10.0 + width > right - 2.0 {
        (p + egui::vec2(-10.0, 10.0), egui::Align2::RIGHT_TOP)
    } else {
        (p + egui::vec2(10.0, 10.0), egui::Align2::LEFT_TOP)
    }
}

/// The line of a finite element result under the status.
pub fn fem_line(r: &Value) -> String {
    let fe = &r["fem"];
    format!(
        "Largest von Mises stress {:.1} MPa (at the nodes, indicative); largest deflection {} mm at {}; mesh of {} nodes, {} elements, element size {:.1} mm.",
        num(&fe["max_von_mises_mpa"]).unwrap_or(0.0),
        sig(num(&r["max_deflection"]["mm"]).unwrap_or(0.0), 3),
        at_text(&r["max_deflection"]["location"]),
        fe["nodes"],
        fe["elements"],
        num(&fe["maxh_mm"]).unwrap_or(0.0),
    )
}

/// The mesh of the body with a safety factor at every corner, from `analysis.check`.
#[derive(Debug, Clone, Default)]
pub struct Overlay {
    pub positions: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// None: no stress there.
    pub safety: Vec<Option<f64>>,
}

pub struct AnalysisUi {
    pub open: bool,
    /// The part the window works on.
    pub doc: Option<String>,
    pub materials: Vec<String>,
    /// The last setup the session gave.
    pub setup: Option<Value>,
    /// The last result of the check.
    pub result: Option<Value>,
    pub overlay: Option<Overlay>,
    /// The bodies (id, revision) the result was worked out for: another model has no colours.
    pub made_for: Vec<(u32, u64)>,
    pub error: Option<String>,
    pub busy: bool,
    pub support: usize,
    pub load: usize,
    pub direction: usize,
    pub size: String,
    pub show_map: bool,
    /// Triangles painted last time, for tests.
    pub painted: usize,
    /// Answers to `analysis.check`, for tests.
    pub answers: u64,
    /// The last command sent and its arguments, for tests.
    pub last: Option<(String, Value)>,
    /// The body chosen in a part with several (None: the only one, or the first with a support).
    pub body: Option<String>,
    /// "All bodies together" is chosen in the Body list (then `body` is None).
    pub all_bodies: bool,
    /// The text file of the last report saved.
    pub report: Option<String>,
    /// The words of the markers drawn over the view last time (`min`, `max deflection ...`), for
    /// tests.
    pub marked: Vec<String>,
    /// Where the texts of the markers were drawn last time (the words and their rectangles), for
    /// tests.
    pub marker_texts: Vec<(String, Rect)>,
    /// The Stress check window as it was drawn last time: the markers keep out from under it.
    pub window_rect: Option<Rect>,
    /// The element size field (empty: automatic).
    pub mesh_text: String,
    /// The field of the largest gap a frictionless contact may close (empty: none).
    pub gap_text: String,
    /// The field of the friction coefficient of a friction contact (empty: the default).
    pub friction_text: String,
    /// Cancel was pressed before the session had started the check: stop it as soon as it shows
    /// on the job board.
    pub cancel_asked: bool,
    /// The last check or report was stopped with Cancel.
    pub cancelled: bool,
    /// The stage and the fraction the progress bar showed last time, for tests.
    pub progress: Option<(String, f64)>,
    /// The Frequencies window (wave 6): natural frequencies and mode shapes of the part, held by
    /// the supports of this setup.
    pub freq: crate::frequencyui::FrequencyUi,
    /// The Tolerance Stack window (wave 6).
    pub stack: crate::stackupui::StackupUi,
    /// Which window's report the file dialog of an analysis report is for.
    pub report_for: ReportFor,
}

/// The window an analysis report (`Purpose::ExportAnalysis`) is saved for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReportFor {
    #[default]
    Frequency,
    Stackup,
}

impl Default for AnalysisUi {
    fn default() -> Self {
        AnalysisUi {
            open: false,
            doc: None,
            materials: Vec::new(),
            setup: None,
            result: None,
            overlay: None,
            made_for: Vec::new(),
            error: None,
            busy: false,
            support: 0,
            load: 0,
            direction: 0,
            size: "100".into(),
            show_map: true,
            painted: 0,
            answers: 0,
            last: None,
            body: None,
            all_bodies: false,
            report: None,
            marked: Vec::new(),
            marker_texts: Vec::new(),
            window_rect: None,
            mesh_text: String::new(),
            gap_text: String::new(),
            friction_text: String::new(),
            cancel_asked: false,
            cancelled: false,
            progress: None,
            freq: crate::frequencyui::FrequencyUi::default(),
            stack: crate::stackupui::StackupUi::default(),
            report_for: ReportFor::Frequency,
        }
    }
}

/// The words of the progress bar: the stage and how far the whole check got.
pub fn progress_words(stage: &str, fraction: f64, seconds: f64, stopping: bool) -> String {
    if stopping {
        return format!("Stopping... ({seconds:.0} s)");
    }
    format!(
        "{stage}: {:.0} % ({seconds:.0} s)",
        (100.0 * fraction).clamp(0.0, 100.0)
    )
}

/// The jobs of the window's own check or report on the session's job board.
fn own_jobs(jobs: &sf_core::progress::Jobs) -> Vec<sf_core::progress::JobInfo> {
    jobs.list()
        .into_iter()
        .filter(|j| j.origin == "gui" && j.command.starts_with("analysis."))
        .collect()
}

/// The colour of a safety factor: red at 1 and below (it yields), orange at 1.2, yellow at 2
/// and green at 3 and above; blended between. No stress (None) is green.
pub fn safety_colour(n: Option<f64>) -> [u8; 3] {
    let Some(n) = n.filter(|x| !x.is_nan()) else {
        return [60, 180, 90];
    };
    let stops: [(f64, [f64; 3]); 4] = [
        (1.0, [220.0, 40.0, 40.0]),
        (1.2, [240.0, 130.0, 40.0]),
        (2.0, [240.0, 210.0, 60.0]),
        (3.0, [60.0, 180.0, 90.0]),
    ];
    if n <= stops[0].0 {
        return stops[0].1.map(|c| c as u8);
    }
    for w in stops.windows(2) {
        let ((n0, c0), (n1, c1)) = (w[0], w[1]);
        if n <= n1 {
            let f = (n - n0) / (n1 - n0);
            return [0, 1, 2].map(|i| (c0[i] + (c1[i] - c0[i]) * f).round() as u8);
        }
    }
    [60, 180, 90]
}

/// The right edge a marker text must stay left of: the view's, or the Stress check window's
/// when the window is over the marker's height.
fn right_of(view: Rect, window: Option<Rect>, p: Pos2) -> f32 {
    match window {
        Some(w) if w.min.x > p.x && p.y > w.min.y - 24.0 && p.y < w.max.y + 24.0 => {
            view.max.x.min(w.min.x)
        }
        _ => view.max.x,
    }
}

/// The overlay in an answer of `analysis.check`.
pub fn overlay_from(r: &Value) -> Option<Overlay> {
    let o = r.get("overlay")?;
    let positions = o["positions"]
        .as_array()?
        .iter()
        .map(|p| {
            let a = p.as_array()?;
            Some([
                a.first()?.as_f64()?,
                a.get(1)?.as_f64()?,
                a.get(2)?.as_f64()?,
            ])
        })
        .collect::<Option<Vec<_>>>()?;
    let triangles = o["triangles"]
        .as_array()?
        .iter()
        .map(|t| {
            let a = t.as_array()?;
            Some([
                a.first()?.as_u64()? as u32,
                a.get(1)?.as_u64()? as u32,
                a.get(2)?.as_u64()? as u32,
            ])
        })
        .collect::<Option<Vec<_>>>()?;
    let safety = o["safety"].as_array()?.iter().map(Value::as_f64).collect();
    Some(Overlay {
        positions,
        triangles,
        safety,
    })
}

/// The names of the beam options the setup has now: axis, buckling K and two supports.
pub fn option_names(options: &Value) -> (&'static str, &'static str, &'static str) {
    let axis = match options["axis"].as_array() {
        None => "Auto",
        Some(a) => {
            let v: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            AXES.iter()
                .find(|(_, x)| {
                    x.is_some_and(|x| v.len() == 3 && (0..3).all(|k| (x[k] - v[k]).abs() < 1e-9))
                })
                .map_or("Custom", |(n, _)| n)
        }
    };
    let k = match options["buckling_k"].as_f64() {
        None => "Auto",
        Some(k) => K_FACTORS
            .iter()
            .find(|(_, x)| x.is_some_and(|x| (x - k).abs() < 1e-9))
            .map_or("Custom", |(n, _)| n),
    };
    let two = if options["two_supports"] == "clamped" {
        TWO_SUPPORTS[1].0
    } else {
        TWO_SUPPORTS[0].0
    };
    (axis, k, two)
}

/// Where Save report starts: the document's own folder, else a Norse ParaCAD folder in the
/// temporary folder. Never the home folder itself.
pub fn report_folder(doc_path: Option<&str>, temp: &std::path::Path) -> std::path::PathBuf {
    doc_path
        .map(std::path::Path::new)
        .and_then(std::path::Path::parent)
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| temp.join("Norse ParaCAD"), std::path::Path::to_path_buf)
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn at_text(v: &Value) -> String {
    let c = |k: usize| v[k].as_f64().unwrap_or(0.0);
    format!("({:.1}, {:.1}, {:.1})", c(0), c(1), c(2))
}

/// The line of the status: the status, the smallest safety factor and where.
pub fn status_line(r: &Value) -> String {
    if no_reliable_value(r) {
        return NO_RELIABLE_VALUE.to_owned();
    }
    let status = r["status"].as_str().unwrap_or("?");
    match num(&r["min_safety"]) {
        Some(n) => format!(
            "Status: {status}. Smallest safety factor {n:.2} ({}) at {}",
            r["weakest"]["kind"].as_str().unwrap_or("beam"),
            at_text(&r["weakest"]["location"])
        ),
        None => format!("Status: {status}. No stress where the loads act"),
    }
}

/// A combo box with a name (for screen readers and tests) and a tooltip.
fn combo(
    ui: &mut egui::Ui,
    label: &str,
    tip: &str,
    selected: String,
    items: impl FnOnce(&mut egui::Ui),
) {
    let r = egui::ComboBox::from_id_salt(("stress", label))
        .selected_text(selected)
        .show_ui(ui, items);
    r.response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label));
    crate::tips::on(r.response, tip, label, None);
}

fn button(ui: &mut egui::Ui, label: &str, tip: &str, enabled: bool, why: Option<&str>) -> bool {
    let b = ui.add_enabled(enabled, egui::Button::new(label));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    crate::tips::on(b, tip, label, if enabled { None } else { why }).clicked()
}

impl Shell {
    pub(crate) fn stress_send(&mut self, name: &str, mut args: Value) {
        let Some(doc) = self.stress.doc.clone() else {
            return;
        };
        args["doc"] = json!(doc);
        if let Some(l) = &self.live {
            l.command(name, args.clone());
            self.stress.last = Some((name.to_owned(), args));
            if name == "analysis.check" || name == "analysis.report" {
                self.stress.busy = true;
                self.stress.cancel_asked = false;
                self.stress.cancelled = false;
                self.stress.progress = None;
            }
        }
    }

    /// The Stress check button: open the window for the part in front.
    pub fn stress_open(&mut self) {
        let part = self.docs.get(self.active).filter(|d| {
            !self.home && d.session && d.session_kind == Some(DocKind::Part) && d.id.is_some()
        });
        let (Some(d), Some(_)) = (part, &self.live) else {
            self.status = "Stress check: open a part first".into();
            return;
        };
        let doc = d.id.clone();
        if self.stress.doc != doc {
            self.stress.result = None;
            self.stress.overlay = None;
            self.stress.error = None;
            self.stress.body = None;
            self.stress.all_bodies = false;
            self.stress.report = None;
        }
        self.stress.doc = doc;
        self.stress.open = true;
        if let Some(l) = &self.live {
            l.command("analysis.materials", json!({}));
        }
        self.stress_send("analysis.setup", json!({}));
        self.status = format!("Stress check: {DISCLAIMER}");
    }

    /// The (id, revision) of the bodies in front, to tell whether a result is for them.
    fn stress_bodies(&self) -> Vec<(u32, u64)> {
        self.docs
            .get(self.active)
            .map(|d| d.bodies.iter().map(|b| (b.id, b.revision)).collect())
            .unwrap_or_default()
    }

    /// The answers of the `analysis.*` commands. `true`: nothing more to do with it.
    pub fn stress_answered(&mut self, name: &str, result: &Value) -> bool {
        if !name.starts_with("analysis.") {
            return false;
        }
        // the windows of wave 6
        if name == "analysis.frequency" {
            self.frequency_answered(result);
            return true;
        }
        if name == "analysis.stackup" {
            self.stackup_answered(result);
            return true;
        }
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
        match name {
            "analysis.materials" => {
                if ok {
                    self.stress.materials = r["materials"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|m| m["name"].as_str().map(str::to_owned))
                        .collect();
                }
            }
            "analysis.report" | "analysis.check"
                if !ok && result["error"]["code"] == sf_core::progress::CANCELLED =>
            {
                // stopped with Cancel: nothing changed, the last result (if any) still stands
                self.stress.busy = false;
                self.stress.cancel_asked = false;
                self.stress.cancelled = true;
                self.stress.progress = None;
                self.stress.error = None;
                if name == "analysis.check" {
                    self.stress.answers += 1;
                }
                self.status = format!("Stress check: {}", sf_core::progress::CANCELLED_MESSAGE);
            }
            "analysis.report" => {
                self.stress.busy = false;
                self.stress.progress = None;
                if ok {
                    let txt = r["text_path"].as_str().unwrap_or("").to_owned();
                    self.status = format!(
                        "Stress report saved: {txt} and {} ({DISCLAIMER})",
                        r["png_path"].as_str().unwrap_or("")
                    );
                    self.stress.report = Some(txt);
                    self.stress.error = None;
                } else {
                    self.stress.error = Some(message());
                }
            }
            "analysis.check" => {
                self.stress.busy = false;
                self.stress.progress = None;
                self.stress.answers += 1;
                if ok {
                    self.stress.overlay = overlay_from(r);
                    self.stress.made_for = self.stress_bodies();
                    self.stress.error = None;
                    let mut res = r.clone();
                    if let Some(o) = res.as_object_mut() {
                        o.remove("overlay");
                    }
                    self.status = format!("Stress check: {}", status_line(&res));
                    self.stress.result = Some(res);
                } else {
                    self.stress.result = None;
                    self.stress.overlay = None;
                    self.stress.error = Some(message());
                }
            }
            _ => {
                if ok {
                    if r["supports"].is_array() {
                        self.stress.mesh_text = mesh_text_of(r);
                        self.stress.gap_text = gap_text_of(r);
                        self.stress.friction_text = friction_text_of(r);
                        self.stress.setup = Some(r.clone());
                    }
                    // the setup changed: the last result no longer says what it would
                    if name != "analysis.setup" {
                        self.stress.result = None;
                        self.stress.overlay = None;
                    }
                    self.stress.error = None;
                } else {
                    self.stress.error = Some(message());
                }
            }
        }
        true
    }

    /// Where Save report starts, and the folder made if it is the temporary one.
    pub fn stress_report_folder(&self) -> std::path::PathBuf {
        let path = self.docs.get(self.active).and_then(|d| d.path.clone());
        let folder = report_folder(path.as_deref(), &std::env::temp_dir());
        let _ = std::fs::create_dir_all(&folder);
        folder
    }

    /// The name Save report of the Frequencies or Tolerance Stack window offers.
    pub fn analysis_report_name(&self, document: &str) -> String {
        match self.stress.report_for {
            ReportFor::Frequency => format!("{document}-frequencies.txt"),
            ReportFor::Stackup => format!("{document}-tolerance-stack.txt"),
        }
    }

    /// The file dialog of the Frequencies or Tolerance Stack window gave a place: the report is
    /// written there as text.
    pub fn analysis_report_picked(&mut self, path: &std::path::Path) {
        let document = self
            .docs
            .get(self.active)
            .map_or_else(|| "(none)".to_owned(), |d| d.title.clone());
        let (text, what) = match self.stress.report_for {
            ReportFor::Frequency => (
                self.stress
                    .freq
                    .result
                    .as_ref()
                    .map(|r| crate::frequencyui::report_text(r, &document)),
                "Frequencies",
            ),
            ReportFor::Stackup => (
                self.stress
                    .stack
                    .result
                    .as_ref()
                    .map(crate::stackupui::report_text),
                "Tolerance Stack",
            ),
        };
        let Some(text) = text else {
            self.status = format!("{what}: run it first, then save the report");
            return;
        };
        let shown = path.display().to_string();
        match std::fs::write(path, text) {
            Ok(()) => {
                self.status = format!("{what} report saved: {shown} ({DISCLAIMER})");
                match self.stress.report_for {
                    ReportFor::Frequency => self.stress.freq.report = Some(shown),
                    ReportFor::Stackup => self.stress.stack.report = Some(shown),
                }
            }
            Err(e) => self.status = format!("{what}: the report could not be written: {e}"),
        }
    }

    /// The file dialog of Save report gave a place: write the report there (the text file and a
    /// PNG beside it).
    pub fn stress_report_picked(&mut self, path: &std::path::Path) {
        let mut args = json!({"path": path.display().to_string(), "overwrite": true});
        if let Some(b) = &self.stress.body {
            args["body"] = json!(b);
        }
        if self.stress.all_bodies {
            args["all_bodies"] = json!(true);
        }
        self.stress_send("analysis.report", args);
        self.status = "Stress report...".into();
    }

    /// The colour map over the 3D view: each triangle of the body that faces the eye, with the
    /// colour of the safety factor at its corners, and a marker at the weakest place.
    pub fn stress_overlay(&mut self, ui: &mut egui::Ui, rect: Rect, i: usize) {
        // the mode shape of the Frequencies window is drawn over the view too
        self.frequency_overlay(ui, rect, i);
        if i != self.active {
            return;
        }
        self.stress.painted = 0;
        self.stress.marked.clear();
        self.stress.marker_texts.clear();
        let fresh = self.stress.made_for == self.stress_bodies();
        let same_doc = self.docs.get(i).and_then(|d| d.id.clone()) == self.stress.doc;
        if !self.stress.open || !self.stress.show_map || !fresh || !same_doc {
            return;
        }
        let Some(o) = &self.stress.overlay else {
            return;
        };
        let window_rect = self.stress.window_rect;
        let cam = self.docs[i].camera;
        let eye = cam.camera(1.0, 2.0).eye;
        let px = |p: [f64; 3]| -> Option<Pos2> {
            let (x, y, _) = cam.project(p, f64::from(rect.width()), f64::from(rect.height()))?;
            Some(Pos2::new(rect.min.x + x as f32, rect.min.y + y as f32))
        };
        let screen: Vec<Option<Pos2>> = o.positions.iter().map(|p| px(*p)).collect();
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let mut mesh = egui::Mesh::default();
        let mut painted = 0;
        for t in &o.triangles {
            let ids = t.map(|k| k as usize);
            let (Some(a), Some(b), Some(c)) = (
                o.positions.get(ids[0]),
                o.positions.get(ids[1]),
                o.positions.get(ids[2]),
            ) else {
                continue;
            };
            let (u, v) = (sub(*b, *a), sub(*c, *a));
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let to_eye = sub(eye, *a);
            if n[0] * to_eye[0] + n[1] * to_eye[1] + n[2] * to_eye[2] <= 0.0 {
                continue;
            }
            let pts: Vec<Pos2> = ids.iter().filter_map(|k| screen[*k]).collect();
            if pts.len() != 3 {
                continue;
            }
            painted += 1;
            for (k, pos) in ids.iter().zip(pts) {
                let [r, g, b] = safety_colour(o.safety.get(*k).copied().flatten());
                mesh.vertices.push(egui::epaint::Vertex {
                    pos,
                    uv: egui::epaint::WHITE_UV,
                    color: Color32::from_rgba_unmultiplied(r, g, b, 200),
                });
            }
            let base = mesh.vertices.len() as u32 - 3;
            mesh.indices.extend([base, base + 1, base + 2]);
        }
        let painter = ui.painter_at(rect);
        if !mesh.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
        self.stress.painted = painted;
        // the weakest place
        if let Some(r) = &self.stress.result {
            let w = &r["weakest"]["location"];
            if let (Some(x), Some(y), Some(z)) = (w[0].as_f64(), w[1].as_f64(), w[2].as_f64())
                && let Some(p) = px([x, y, z])
            {
                painter.circle_stroke(p, 7.0, egui::Stroke::new(2.5, Color32::BLACK));
                painter.circle_stroke(p, 7.0, egui::Stroke::new(1.2, Color32::WHITE));
                let font = egui::FontId::proportional(12.0);
                let width = painter
                    .layout_no_wrap("min".to_owned(), font.clone(), Color32::WHITE)
                    .size()
                    .x;
                // above the point (the deflection marker's text is below its point)
                let (below, align) = label_anchor(p, width, right_of(rect, window_rect, p));
                let at = Pos2::new(below.x, p.y - 10.0);
                let align = if align == egui::Align2::LEFT_TOP {
                    egui::Align2::LEFT_BOTTOM
                } else {
                    egui::Align2::RIGHT_BOTTOM
                };
                let shown = painter.text(at, align, "min", font, Color32::WHITE);
                self.stress.marker_texts.push(("min".to_owned(), shown));
                self.stress.marked.push("min".to_owned());
            }
            // the largest deflection
            let d = &r["max_deflection"];
            let w = &d["location"];
            if let (Some(x), Some(y), Some(z), Some(mm)) = (
                w[0].as_f64(),
                w[1].as_f64(),
                w[2].as_f64(),
                d["mm"].as_f64(),
            ) && let Some(p) = px([x, y, z])
            {
                let words = max_deflection_label(mm);
                let square = Rect::from_center_size(p, egui::vec2(11.0, 11.0));
                let blue = crate::theme::tokens_of(ui).info;
                painter.rect_stroke(
                    square,
                    0.0,
                    egui::Stroke::new(2.5, Color32::BLACK),
                    egui::StrokeKind::Middle,
                );
                painter.rect_stroke(
                    square,
                    0.0,
                    egui::Stroke::new(1.2, blue),
                    egui::StrokeKind::Middle,
                );
                let font = egui::FontId::proportional(12.0);
                let width = painter
                    .layout_no_wrap(words.clone(), font.clone(), blue)
                    .size()
                    .x;
                let (at, align) = label_anchor(p, width, right_of(rect, window_rect, p));
                let shown = painter.text(at, align, &words, font, blue);
                self.stress.marker_texts.push((words.clone(), shown));
                self.stress.marked.push(words);
            }
        }
    }

    /// The scale of the colour map: safety factor 1 (red) to 3 and more (green).
    fn stress_legend(ui: &mut egui::Ui) {
        let w = 220.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 14.0), egui::Sense::hover());
        let steps = 44;
        for k in 0..steps {
            let n = 0.8 + 2.4 * f64::from(k) / f64::from(steps - 1);
            let [r, g, b] = safety_colour(Some(n));
            let x0 = rect.min.x + w * k as f32 / steps as f32;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    Pos2::new(x0, rect.min.y),
                    Pos2::new(x0 + w / steps as f32 + 0.5, rect.max.y),
                ),
                0.0,
                Color32::from_rgb(r, g, b),
            );
        }
        resp.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Label,
                true,
                "Safety factor scale: red at 1 or below, orange 1.2, yellow 2, green 3 or more",
            )
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("1 or less: yields").small());
            ui.add_space(30.0);
            ui.label(RichText::new("2").small());
            ui.add_space(30.0);
            ui.label(RichText::new("3 or more").small());
        });
    }

    /// Whether the part the Stress check window checks is the document in front (and Home is
    /// not over it).
    pub fn stress_in_front(&self) -> bool {
        !self.home
            && self.stress.doc.is_some()
            && self.docs.get(self.active).and_then(|d| d.id.clone()) == self.stress.doc
    }

    /// Close the Stress check window (its Close button, Esc): its words leave the status line.
    pub fn stress_close(&mut self) {
        self.stress.open = false;
        if self.status.starts_with("Stress check:") {
            self.status.clear();
        }
    }

    /// The window. It belongs to its part: while another document (or Home) is in front it is
    /// not shown (run 3: it stood over other documents and the Drawing saying "The part this
    /// window checks is not in front"); it comes back as it was when its part is in front again.
    pub fn stress_ui(&mut self, ctx: &egui::Context) {
        // the windows of wave 6 are drawn with it
        self.frequency_ui(ctx);
        self.stackup_ui(ctx);
        if !self.stress.open || !self.stress_in_front() {
            self.stress.window_rect = None;
            return;
        }
        let mut close = false;
        let mut save = false;
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let face_point = self
            .docs
            .get(self.active)
            .filter(|d| d.face_selected())
            .and_then(|d| d.element_point());
        let in_front = self.docs.get(self.active).and_then(|d| d.id.clone()) == self.stress.doc;
        let fresh = self.stress.made_for == self.stress_bodies();
        let board = self.live.as_ref().map(|l| l.host.jobs());
        // In the dialog shell: the title with its purpose, the setup and the result in a body
        // that scrolls when the room is short (two bodies and every option are taller than a
        // short view), and under it, always in sight, the progress of a running check and the
        // footer with Run as the one primary (run 3: at 1280x720 Run and Close were reached only
        // by scrolling).
        let keep = self.view_window_keep();
        let opening = self.stress.window_rect.is_none();
        let guess = self
            .stress
            .window_rect
            .map_or(WINDOW_GUESS, |r| r.height())
            .min(keep.height());
        let (window, _) = self.at_view_right_fitting(
            ctx,
            egui::Window::new("Stress check"),
            egui::Id::new(WINDOW),
            guess,
            opening,
        );
        let window = window.resizable(false).default_width(WIDTH);
        // the purpose line gives way in a short room (the fields keep it)
        let purpose = crate::dialogshell::purpose_of("Stress check")
            .filter(|_| keep.height() >= COMPACT_BELOW);
        let head = crate::dialogshell::Head::new("Stress check").purpose(purpose);
        let busy = self.stress.busy;
        let result_key = self.stress.result.as_ref().map(Value::to_string);
        let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW), window, &head, |ui| {
            ui.set_width(WIDTH);
            // what stands under the body: the progress row of a running check, the footer
            // and the window's margin and edge
            let line = ui.spacing().interact_size.y;
            let gap = ui.spacing().item_spacing.y;
            let below = crate::dialogshell::footer_height(ui)
                + if busy { line + gap } else { 0.0 }
                + ui.spacing().window_margin.sum().y
                + 2.0 * crate::theme::stroke::HAIRLINE
                + gap;
            let room =
                (keep.height() - crate::dialogshell::title_height(ui, purpose.is_some()) - below)
                    .max(3.0 * line);
            egui::ScrollArea::vertical()
                    .id_salt("stress-window-scroll")
                    .max_height(room)
                    // (egui gives a new window's inside only the height it measured on its first
                    // frame; when it does scroll it is the whole room)
                    .min_scrolled_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                ui.set_width(WIDTH - ui.spacing().scroll.allocated_width());
                let warn = crate::theme::tokens_of(ui).warning;
                let d = ui.label(RichText::new(DISCLAIMER).strong().color(warn));
                d.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, DISCLAIMER));
                let word = self
                    .stress
                    .result
                    .as_ref()
                    .and_then(|r| r["method"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| {
                        self.stress
                            .setup
                            .as_ref()
                            .and_then(|s| s["options"]["method"].as_str().map(str::to_owned))
                            .unwrap_or_else(|| "auto".to_owned())
                    });
                let how = method_words(&word);
                let l = ui.label(RichText::new(how).weak().small());
                l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, how));
                ui.separator();
                let st = &mut self.stress;
                let setup = st.setup.clone().unwrap_or(Value::Null);
                // the material
                ui.horizontal(|ui| {
                    ui.label("Material");
                    let now = setup["material_used"]
                        .as_str()
                        .unwrap_or("(choose one)")
                        .to_owned();
                    let mut picked: Option<String> = None;
                    combo(ui, "Material", "stress:Material", now, |ui| {
                        for m in &st.materials {
                            if ui.selectable_label(false, m).clicked() {
                                picked = Some(m.clone());
                            }
                        }
                    });
                    if let Some(m) = picked {
                        send.push(("analysis.set_options", json!({"material": m})));
                    }
                });
                // the body, when the part has more than one
                let bodies: Vec<String> = setup["bodies"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["name"].as_str().map(str::to_owned))
                    .collect();
                if bodies.len() > 1 {
                    ui.horizontal(|ui| {
                        ui.label("Body");
                        let now = if st.all_bodies {
                            ALL_BODIES.to_owned()
                        } else {
                            st.body
                                .clone()
                                .unwrap_or_else(|| "(first with a support)".into())
                        };
                        let mut picked: Option<String> = None;
                        let mut together = false;
                        combo(ui, "Body", "stress:Body", now, |ui| {
                            for b in &bodies {
                                if ui
                                    .selectable_label(
                                        !st.all_bodies && st.body.as_deref() == Some(b),
                                        b,
                                    )
                                    .clicked()
                                {
                                    picked = Some(b.clone());
                                }
                            }
                            if ui.selectable_label(st.all_bodies, ALL_BODIES).clicked() {
                                together = true;
                            }
                        });
                        if together && !st.all_bodies {
                            st.all_bodies = true;
                            st.body = None;
                            st.result = None;
                            st.overlay = None;
                        } else if let Some(b) = picked
                            && (st.all_bodies || st.body.as_deref() != Some(&b))
                        {
                            st.all_bodies = false;
                            st.body = Some(b);
                            st.result = None;
                            st.overlay = None;
                        }
                    });
                    // how touching bodies are joined when they are checked together; for a
                    // frictionless (or friction) contact on the same row the friction
                    // coefficient, the gap that may close and holding sideways (so the window
                    // does not grow)
                    let contact_now = contact_name(&setup["options"]);
                    ui.horizontal(|ui| {
                        ui.label("Contact");
                        combo(ui, "Contact", "stress:Contact", contact_now.to_owned(), |ui| {
                            for (name, word) in CONTACTS {
                                if ui.selectable_label(contact_now == *name, *name).clicked() {
                                    send.push(("analysis.set_options", json!({"contact": word})));
                                }
                            }
                        });
                        if contact_now == "Friction" {
                            ui.label("\u{3bc}");
                            let t = ui.add(
                                egui::TextEdit::singleline(&mut st.friction_text)
                                    .desired_width(30.0)
                                    .hint_text("0.3"),
                            );
                            t.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::TextEdit,
                                    true,
                                    "Friction coefficient",
                                )
                            });
                            let t = crate::tips::on(
                                t,
                                "stress:Friction coefficient",
                                "Friction coefficient",
                                None,
                            );
                            if t.lost_focus() {
                                match parse_friction(&st.friction_text) {
                                    Ok(mu) => {
                                        let now = setup["options"]["contact_friction"]
                                            .as_f64()
                                            .unwrap_or(DEFAULT_FRICTION);
                                        if mu != now {
                                            send.push((
                                                "analysis.set_options",
                                                json!({"contact_friction": mu}),
                                            ));
                                        }
                                    }
                                    Err(e) => {
                                        st.error = Some(e);
                                        st.friction_text = friction_text_of(&setup);
                                    }
                                }
                            }
                        }
                        if contact_now == "Frictionless" || contact_now == "Friction" {
                            ui.label("Gap");
                            // (the unit inside the field)
                            let t = crate::theme::paint::field(
                                ui,
                                egui::TextEdit::singleline(&mut st.gap_text)
                                    .desired_width(40.0 + crate::dialogshell::unit_room(ui, "mm"))
                                    .hint_text("0"),
                                "mm",
                            );
                            t.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, "Contact gap")
                            });
                            let t = crate::tips::on(t, "stress:Contact gap", "Contact gap", None);
                            if t.lost_focus() {
                                match parse_contact_gap(&st.gap_text) {
                                    Ok(g) => {
                                        let now =
                                            setup["options"]["contact_gap"].as_f64().unwrap_or(0.0);
                                        if g != now {
                                            send.push((
                                                "analysis.set_options",
                                                json!({"contact_gap": g}),
                                            ));
                                        }
                                    }
                                    Err(e) => {
                                        st.error = Some(e);
                                        st.gap_text = gap_text_of(&setup);
                                    }
                                }
                            }
                            let mut hold = setup["options"]["contact_stabilise"] == json!(true);
                            let c = crate::theme::paint::checkbox(ui, &mut hold, "Hold sideways");
                            c.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::Checkbox,
                                    true,
                                    hold,
                                    "Hold sideways",
                                )
                            });
                            let c =
                                crate::tips::on(c, "stress:Hold sideways", "Hold sideways", None);
                            if c.changed() {
                                send.push((
                                    "analysis.set_options",
                                    json!({"contact_stabilise": hold}),
                                ));
                            }
                        }
                    });
                    // the material of each body (its own, or the check's), folded away
                    let own = setup["body_materials"]
                        .as_object()
                        .map_or(0, serde_json::Map::len);
                    let title = if own == 0 {
                        "Materials of the bodies".to_owned()
                    } else {
                        format!("Materials of the bodies ({own} of their own)")
                    };
                    egui::CollapsingHeader::new(title)
                        .id_salt("stress_body_materials")
                        .default_open(false)
                        .show(ui, |ui| {
                            for b in &bodies {
                                ui.horizontal(|ui| {
                                    ui.label(b.as_str());
                                    let label = format!("Material of {b}");
                                    let now = body_material_text(&setup, b);
                                    let mut picked: Option<String> = None;
                                    combo(ui, &label, "stress:Body material", now, |ui| {
                                        if ui.selectable_label(false, SAME_AS_PART).clicked() {
                                            picked = Some(String::new());
                                        }
                                        for m in &st.materials {
                                            if ui.selectable_label(false, m).clicked() {
                                                picked = Some(m.clone());
                                            }
                                        }
                                    });
                                    if let Some(m) = picked {
                                        send.push((
                                            "analysis.set_body_material",
                                            json!({"body": b, "material": m}),
                                        ));
                                    }
                                });
                            }
                        });
                }
                // supports
                ui.label(RichText::new("Supports").strong());
                ui.horizontal(|ui| {
                    combo(
                        ui,
                        "Support kind",
                        "stress:Support kind",
                        SUPPORTS[st.support].0.to_owned(),
                        |ui| {
                            for (i, (name, _)) in SUPPORTS.iter().enumerate() {
                                ui.selectable_value(&mut st.support, i, *name);
                            }
                        },
                    );
                    if button(
                        ui,
                        "Add support",
                        "stress:Add support",
                        face_point.is_some() && in_front,
                        Some("Select a face in the 3D view first."),
                    ) && let Some(p) = face_point
                    {
                        send.push((
                            "analysis.add_support",
                            json!({"kind": SUPPORTS[st.support].1, "face": {"near": p}}),
                        ));
                    }
                });
                // loads
                ui.label(RichText::new("Loads").strong());
                let (_, kind, unit) = LOADS[st.load];
                ui.horizontal(|ui| {
                    combo(
                        ui,
                        "Load kind",
                        "stress:Load kind",
                        LOADS[st.load].0.to_owned(),
                        |ui| {
                            for (i, (name, _, _)) in LOADS.iter().enumerate() {
                                ui.selectable_value(&mut st.load, i, *name);
                            }
                        },
                    );
                    if !unit.is_empty() {
                        let t = crate::theme::paint::field(
                            ui,
                            egui::TextEdit::singleline(&mut st.size)
                                .desired_width(70.0 + crate::dialogshell::unit_room(ui, unit)),
                            unit,
                        );
                        t.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "Load size")
                        });
                        crate::tips::on(t, "stress:Load size", "Load size", None);
                    }
                });
                let size = st.size.trim().parse::<f64>().ok().filter(|x| x.is_finite());
                ui.horizontal(|ui| {
                    if kind != "pressure" {
                        combo(
                            ui,
                            "Direction",
                            "stress:Direction",
                            DIRECTIONS[st.direction].0.to_owned(),
                            |ui| {
                                for (i, (name, _)) in DIRECTIONS.iter().enumerate() {
                                    ui.selectable_value(&mut st.direction, i, *name);
                                }
                            },
                        );
                    }
                    let needs_face = kind != "gravity";
                    let can = in_front
                        && (!needs_face || face_point.is_some())
                        && (kind == "gravity" || size.is_some());
                    let why = if size.is_none() && kind != "gravity" {
                        "Type the size of the load as a number."
                    } else {
                        "Select a face in the 3D view first."
                    };
                    if button(ui, "Add load", "stress:Add load", can, Some(why)) {
                        let dir = DIRECTIONS[st.direction].1;
                        let args = match (kind, face_point) {
                            ("gravity", _) => Some(json!({"kind": "gravity", "direction": dir})),
                            ("pressure", Some(p)) => Some(json!({"kind": "pressure",
                                "face": {"near": p}, "pressure": size.unwrap_or(0.0)})),
                            (k, Some(p)) => Some(json!({"kind": k, "face": {"near": p},
                                "magnitude": size.unwrap_or(0.0), "direction": dir})),
                            _ => None,
                        };
                        if let Some(a) = args {
                            send.push(("analysis.add_load", a));
                        }
                    }
                });
                // what is set up
                let mut items: Vec<(String, String, bool)> = Vec::new();
                for key in ["supports", "loads"] {
                    for x in setup[key].as_array().into_iter().flatten() {
                        items.push((
                            x["id"].as_str().unwrap_or("").to_owned(),
                            x["text"].as_str().unwrap_or("").to_owned(),
                            x["resolved"] == json!(false),
                        ));
                    }
                }
                if items.is_empty() {
                    ui.label(
                        RichText::new(
                            "Select a face in the 3D view, then add a support and a load.",
                        )
                        .weak(),
                    );
                }
                for (id, text, lost) in items {
                    ui.horizontal(|ui| {
                        let words = if lost {
                            format!("{text} (lost its face: remove it and add it again)")
                        } else {
                            text
                        };
                        let l = ui.label(if lost {
                            RichText::new(words.as_str()).color(warn)
                        } else {
                            RichText::new(words.as_str())
                        });
                        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &words));
                        let name = format!("Remove {id}");
                        if crate::dialogshell::remove_button_for(ui, &name, "stress:Remove", None)
                            .clicked()
                        {
                            send.push(("analysis.remove", json!({"id": id})));
                        }
                    });
                }
                // the beam options
                let (axis_now, k_now, two_now) = option_names(&setup["options"]);
                ui.horizontal(|ui| {
                    ui.label("Beam axis");
                    combo(ui, "Beam axis", "stress:Beam axis", axis_now.to_owned(), |ui| {
                        for (name, a) in AXES {
                            if ui.selectable_label(axis_now == *name, *name).clicked() {
                                send.push((
                                    "analysis.set_options",
                                    match a {
                                        Some(v) => json!({"axis": v}),
                                        None => json!({"auto_axis": true}),
                                    },
                                ));
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Buckling");
                    combo(ui, "Buckling K", "stress:Buckling K", k_now.to_owned(), |ui| {
                        for (name, k) in K_FACTORS {
                            if ui.selectable_label(k_now == *name, *name).clicked() {
                                send.push((
                                    "analysis.set_options",
                                    match k {
                                        Some(k) => json!({"buckling_k": k}),
                                        None => json!({"auto_k": true}),
                                    },
                                ));
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Two supports");
                    combo(
                        ui,
                        "Two supports",
                        "stress:Two supports",
                        two_now.to_owned(),
                        |ui| {
                            for (name, word) in TWO_SUPPORTS {
                                if ui.selectable_label(two_now == *name, *name).clicked() {
                                    send.push((
                                        "analysis.set_options",
                                        json!({"two_supports": word}),
                                    ));
                                }
                            }
                        },
                    );
                });
                let method_now = method_name(&setup["options"]);
                ui.horizontal(|ui| {
                    ui.label("Method");
                    combo(ui, "Method", "stress:Method", method_now.to_owned(), |ui| {
                        for (name, word) in METHODS {
                            if ui.selectable_label(method_now == *name, *name).clicked() {
                                send.push(("analysis.set_options", json!({"method": word})));
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Element size");
                    // as wide as its hint "automatic" needs (70 points showed "automa...")
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let hint_w = ui
                        .painter()
                        .layout_no_wrap(MESH_HINT.to_owned(), font, egui::Color32::PLACEHOLDER)
                        .size()
                        .x;
                    let t = crate::theme::paint::field(
                        ui,
                        egui::TextEdit::singleline(&mut st.mesh_text)
                            .desired_width(
                                70.0_f32.max(hint_w + crate::theme::space::LG)
                                    + crate::dialogshell::unit_room(ui, "mm"),
                            )
                            .hint_text(MESH_HINT),
                        "mm",
                    );
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Element size")
                    });
                    let t = crate::tips::on(t, "stress:Element size", "Element size", None);
                    if t.lost_focus() {
                        match parse_element_size(&st.mesh_text) {
                            Ok(h) => {
                                if h != setup["options"]["mesh_size"].as_f64() {
                                    send.push((
                                        "analysis.set_options",
                                        json!({"mesh_size": h.unwrap_or(0.0)}),
                                    ));
                                }
                            }
                            Err(e) => {
                                st.error = Some(e);
                                st.mesh_text = mesh_text_of(&setup);
                            }
                        }
                    }
                });
                let limit = node_limit_of(&setup);
                ui.horizontal(|ui| {
                    ui.label("Node limit");
                    combo(
                        ui,
                        "Node limit",
                        "stress:Node limit",
                        node_limit_text(limit),
                        |ui| {
                            for n in NODE_LIMITS {
                                if ui
                                    .selectable_label(limit == *n, node_limit_text(*n))
                                    .clicked()
                                    && limit != *n
                                {
                                    send.push((
                                        "analysis.set_options",
                                        json!({"node_limit": n}),
                                    ));
                                }
                            }
                        },
                    );
                });
                if limit > DEFAULT_NODE_LIMIT {
                    ui.label(
                        egui::RichText::new(NODE_LIMIT_WARNING)
                            .small()
                            .color(ui.visuals().warn_fg_color),
                    );
                }
                let c = crate::theme::paint::checkbox(ui, &mut st.show_map, "Show colour map");
                let on = st.show_map;
                c.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Checkbox, true, on, "Show colour map")
                });
                crate::tips::on(c, "stress:Show colour map", "Show colour map", None);
                if st.cancelled && !busy {
                    let t = sf_core::progress::CANCELLED_MESSAGE;
                    let l = ui.label(RichText::new(t).color(warn));
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, t));
                }
                if let Some(e) = &st.error {
                    ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                }
                if let Some(r) = &st.result {
                    // a result that has just come is scrolled into sight
                    let at = ui.cursor();
                    let seen = egui::Id::new(WINDOW).with("result-seen");
                    let was: Option<String> = ui.ctx().data(|d| d.get_temp(seen));
                    if was != result_key {
                        ui.ctx().data_mut(|d| d.insert_temp(seen, result_key.clone()));
                        ui.scroll_to_rect(
                            egui::Rect::from_min_size(at.min, egui::vec2(at.width(), 3.0 * line)),
                            Some(egui::Align::TOP),
                        );
                    }
                    let line = status_line(r);
                    let k = crate::theme::tokens_of(ui);
                    let colour = match r["status"].as_str() {
                        Some("ok") => k.success,
                        Some("marginal") => k.warning,
                        _ => k.danger,
                    };
                    let l = ui.label(RichText::new(line.as_str()).strong().color(colour));
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &line));
                    let none = no_reliable_value(r);
                    let b = &r["beam"];
                    let more = if none {
                        String::new()
                    } else if r["method"] == "fem" {
                        fem_line(r)
                    } else {
                        format!(
                        "Largest stress {:.1} MPa; largest deflection {} mm at {}; {} along its axis, {:.0} mm span.",
                        num(&b["max_sigma_mpa"]).unwrap_or(0.0),
                        sig(num(&b["max_deflection_mm"]).unwrap_or(0.0), 3),
                        at_text(&b["max_deflection_at"]),
                        b["case"].as_str().unwrap_or("").replace('_', " "),
                        num(&b["span_mm"]).unwrap_or(0.0),
                    )
                    };
                    if !none {
                        let l = ui.label(more.as_str());
                        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &more));
                    }
                    if bodies.len() > 1 {
                        let which = format!("Body: {}", r["body"].as_str().unwrap_or("?"));
                        let l = ui.label(which.as_str());
                        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &which));
                    }
                    if let Some(line) = contact_line(r) {
                        let l = ui.label(line.as_str());
                        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &line));
                    }
                    for reg in r["regions"].as_array().into_iter().flatten() {
                        let text = match reg["kind"].as_str() {
                            Some("buckling") => format!(
                                "Buckling: safety factor {:.2}",
                                num(&reg["safety"]).unwrap_or(f64::INFINITY)
                            ),
                            Some("notch") => format!(
                                "Sharp inside corner at {}: Kt about {:.1}, safety factor {:.2}{}",
                                at_text(&reg["location"]),
                                num(&reg["kt"]).unwrap_or(0.0),
                                num(&reg["safety"]).unwrap_or(f64::INFINITY),
                                if reg["counts"] == json!(true) {
                                    ""
                                } else {
                                    " (for fatigue; not in the status)"
                                }
                            ),
                            Some("thin_wall") => format!(
                                "Thin wall: {:.2} mm at {} (limit {} mm)",
                                num(&reg["thinnest_mm"]).unwrap_or(0.0),
                                at_text(&reg["location"]),
                                num(&reg["limit_mm"]).unwrap_or(0.0)
                            ),
                            _ => continue,
                        };
                        ui.label(RichText::new(text).small());
                    }
                    for w in r["warnings"].as_array().into_iter().flatten() {
                        if let Some(w) = w.as_str() {
                            ui.label(RichText::new(w).weak().small());
                        }
                    }
                    if !fresh {
                        ui.label(
                            RichText::new("The model has changed since: press Run again.")
                                .color(warn),
                        );
                    }
                    if !none {
                        Self::stress_legend(ui);
                    }
                }
                if let Some(p) = &st.report {
                    let t = format!("Report saved: {p}");
                    let l = ui.label(RichText::new(t.as_str()).weak().small());
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                }
                    });
            // pinned under the body: the progress of a running check, then the footer
            let st = &mut self.stress;
            if busy {
                // the check runs on the session: its stage and progress are on the job board
                let mine = board.as_deref().map(own_jobs).unwrap_or_default();
                if st.cancel_asked
                    && let Some(b) = board.as_deref()
                {
                    for j in mine.iter().filter(|j| !j.cancel_requested) {
                        b.cancel(j.id);
                    }
                }
                let job = mine.first();
                let stopping = st.cancel_asked || job.is_some_and(|j| j.cancel_requested);
                let (stage, fraction, seconds) = job
                    .map_or(("Waiting for the session".to_owned(), 0.0, 0.0), |j| {
                        (j.stage.clone(), j.fraction, j.seconds)
                    });
                st.progress = Some((stage.clone(), fraction));
                let words = progress_words(&stage, fraction, seconds, stopping);
                ui.horizontal(|ui| {
                    let bar = ui.add(
                        egui::ProgressBar::new(fraction as f32)
                            .text(words.as_str())
                            .desired_width(280.0)
                            .animate(job.is_none_or(|j| j.stage_fraction.is_none())),
                    );
                    bar.widget_info(|| {
                        let mut i = WidgetInfo::labeled(
                            WidgetType::ProgressIndicator,
                            true,
                            "Check progress",
                        );
                        i.value = Some(fraction);
                        i
                    });
                    crate::tips::on(bar, "stress:Progress", "Check progress", None);
                    if button(
                        ui,
                        "Cancel",
                        "stress:Cancel",
                        !stopping,
                        Some("Already stopping: it stops at the next safe point."),
                    ) {
                        st.cancel_asked = true;
                        if let Some(b) = board.as_deref() {
                            for j in &mine {
                                b.cancel(j.id);
                            }
                        }
                    }
                });
                // keep the bar moving while the session works
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            crate::dialogshell::footer(ui, None, |ui| {
                // (laid out from the right: the primary first)
                let label = if busy { "Checking..." } else { "Run" };
                let can = !busy && in_front;
                let r = crate::dialogshell::primary_button(ui, label, can);
                if crate::tips::on(r, "stress:Run", label, None).clicked() && can {
                    let mut args = json!({"overlay": true});
                    if let Some(b) = &st.body {
                        args["body"] = json!(b);
                    }
                    if st.all_bodies {
                        args["all_bodies"] = json!(true);
                    }
                    send.push(("analysis.check", args));
                }
                if button(ui, "Close", "stress:Close", true, None) {
                    close = true;
                }
                if button(
                    ui,
                    "Save report",
                    "stress:Save report",
                    !busy && in_front && st.result.is_some(),
                    Some("Run the check first."),
                ) {
                    save = true;
                }
            });
        });
        self.stress.window_rect = shown.rect;
        for (name, args) in send {
            self.stress_send(name, args);
        }
        if save {
            self.ask_file(crate::files::Purpose::ExportReport);
        }
        if close {
            self.stress_close();
        }
    }
}

//! The Natural Frequencies window (wave 6): the natural frequencies and mode shapes of the part
//! in front, treated as a beam along its long axis and held by the supports of its stress-check
//! setup (`analysis.frequency`, worked out in `sf-analysis`). The window lists the modes in a
//! table; the mode chosen is drawn over the 3D view as the part's edges moved by the mode shape,
//! coloured from blue (still) to red (moves most), and can swing to and fro. Save report writes
//! the table as a text file.
//!
//! Nothing is worked out here except where the edges go and their colour: the frequencies and the
//! shapes are the command's, the same an agent gets. Every result is indicative, not a
//! certification, and the window says so.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_core::model::DocKind;

use crate::analysisui::{DISCLAIMER, sig};
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "frequency_window";

/// The title of the window and the name of its ribbon button.
pub const TITLE: &str = "Frequencies";

/// How wide the inside of the window is.
pub const WIDTH: f32 = 360.0;

/// About how tall the window is when it opens.
const WINDOW_GUESS: f32 = 520.0;

/// What the window says the beam model leaves out (the command's note says it in full).
pub const MODEL_WORDS: &str =
    "The part is treated as a beam along its long axis, held by the stress check's supports.";

/// How many modes the window asks for at first, and at most.
pub const DEFAULT_MODES: usize = 6;
pub const MAX_MODES: usize = 20;

/// The number of pieces along the part at first (as the command's default), and the range.
pub const DEFAULT_PIECES: usize = 24;
pub const PIECES: std::ops::RangeInclusive<usize> = 4..=100;

/// The largest swing of the drawn shape at first, in % of the size of the beam.
pub const DEFAULT_AMPLITUDE: f64 = 10.0;

/// How long one swing of the animated shape takes on screen, in seconds (a slow swing the eye
/// can follow, not the real frequency).
pub const SWING_SECONDS: f64 = 1.6;

/// The state of the window.
#[derive(Debug, Clone)]
pub struct FrequencyUi {
    pub open: bool,
    /// The part the window works on.
    pub doc: Option<String>,
    /// The last answer of `analysis.frequency`.
    pub result: Option<Value>,
    /// The bodies (id, revision) the result was worked out for.
    pub made_for: Vec<(u32, u64)>,
    /// The supports of the setup when Run was pressed: another set makes the result old.
    pub supports_run: Option<String>,
    pub error: Option<String>,
    pub busy: bool,
    pub modes: usize,
    pub pieces: usize,
    /// The mode drawn (index into the result's modes).
    pub mode: usize,
    pub show_shape: bool,
    pub animate: bool,
    /// The largest swing, % of the size of the beam.
    pub amplitude: f64,
    /// Answers to `analysis.frequency`, for tests.
    pub answers: u64,
    /// The last command sent and its arguments, for tests.
    pub last: Option<(String, Value)>,
    /// The text file of the last report saved.
    pub report: Option<String>,
    /// Edge pieces drawn over the view last time, for tests.
    pub painted: usize,
    /// The factor the shape was drawn with last time (-1 to 1 while it swings), for tests.
    pub swing: f64,
    /// Where the point of the edges that moves most was drawn last time, for tests.
    pub far_point: Option<Pos2>,
    /// The window as it was drawn last time.
    pub window_rect: Option<Rect>,
}

impl Default for FrequencyUi {
    fn default() -> Self {
        FrequencyUi {
            open: false,
            doc: None,
            result: None,
            made_for: Vec::new(),
            supports_run: None,
            error: None,
            busy: false,
            modes: DEFAULT_MODES,
            pieces: DEFAULT_PIECES,
            mode: 0,
            show_shape: true,
            animate: true,
            amplitude: DEFAULT_AMPLITUDE,
            answers: 0,
            last: None,
            report: None,
            painted: 0,
            swing: 0.0,
            far_point: None,
            window_rect: None,
        }
    }
}

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn v3(v: &Value) -> Option<V3> {
    Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?])
}

/// The beam mesh and one mode's shape, read from an answer of `analysis.frequency`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModeShape {
    pub nodes: Vec<V3>,
    pub elements: Vec<[usize; 2]>,
    /// Per node: movement x, y, z and turning about x, y, z.
    pub shape: Vec<[f64; 6]>,
}

impl ModeShape {
    /// Mode `k` of an answer (None when the answer has no shapes or they do not fit the mesh).
    pub fn of(r: &Value, k: usize) -> Option<ModeShape> {
        let nodes: Vec<V3> = r["mesh"]["nodes"]
            .as_array()?
            .iter()
            .map(v3)
            .collect::<Option<_>>()?;
        let elements: Vec<[usize; 2]> = r["mesh"]["elements"]
            .as_array()?
            .iter()
            .map(|e| Some([e[0].as_u64()? as usize, e[1].as_u64()? as usize]))
            .collect::<Option<_>>()?;
        let shape: Vec<[f64; 6]> = r["modes"][k]["shape"]
            .as_array()?
            .iter()
            .map(|s| {
                let mut out = [0.0; 6];
                for (i, o) in out.iter_mut().enumerate() {
                    *o = s[i].as_f64()?;
                }
                Some(out)
            })
            .collect::<Option<_>>()?;
        if shape.len() != nodes.len()
            || elements
                .iter()
                .any(|e| e[0] >= nodes.len() || e[1] >= nodes.len())
        {
            return None;
        }
        Some(ModeShape {
            nodes,
            elements,
            shape,
        })
    }

    /// How a point of the body moves in this mode: the beam element nearest to it is found, the
    /// movement and turning of its two nodes are blended by where the point is along it, and the
    /// point is carried with the section as a rigid piece: `u + theta x (p - c)`, with `c` the
    /// point on the beam's line across from `p`.
    pub fn movement_at(&self, p: V3) -> Option<V3> {
        let mut best: Option<(f64, usize, f64)> = None;
        for (k, e) in self.elements.iter().enumerate() {
            let (a, b) = (self.nodes[e[0]], self.nodes[e[1]]);
            let ab = sub(b, a);
            let len2 = dot(ab, ab);
            let t = if len2 > 0.0 {
                (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let c = [a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]];
            let d = sub(p, c);
            let dist = dot(d, d);
            if best.is_none_or(|(bd, _, _)| dist < bd) {
                best = Some((dist, k, t));
            }
        }
        let (_, k, t) = best?;
        let e = self.elements[k];
        let (a, b) = (self.nodes[e[0]], self.nodes[e[1]]);
        let (sa, sb) = (self.shape[e[0]], self.shape[e[1]]);
        let s: [f64; 6] = std::array::from_fn(|i| (1.0 - t) * sa[i] + t * sb[i]);
        let c = [
            a[0] + t * (b[0] - a[0]),
            a[1] + t * (b[1] - a[1]),
            a[2] + t * (b[2] - a[2]),
        ];
        let turn = cross([s[3], s[4], s[5]], sub(p, c));
        Some([s[0] + turn[0], s[1] + turn[1], s[2] + turn[2]])
    }

    /// The size of the beam: the diagonal of the box around its nodes, mm.
    pub fn size(&self) -> f64 {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &self.nodes {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let d = sub(hi, lo);
        let s = dot(d, d).sqrt();
        if s.is_finite() { s } else { 0.0 }
    }
}

/// The colour of a movement on the scale of the drawn shape: blue where the part keeps still,
/// through green and yellow, to red where it moves most (`t` from 0 to 1).
pub fn movement_colour(t: f64) -> [u8; 3] {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    crate::inspectui::ramp(1.0 - t)
}

fn tint(c: [u8; 3], alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha)
}

/// The swing of the animated shape at `seconds`: from -1 to 1 and back in [`SWING_SECONDS`].
pub fn swing_at(seconds: f64) -> f64 {
    (std::f64::consts::TAU * seconds / SWING_SECONDS).sin()
}

/// The axis a mode's mass mostly moves along, and its share: `("Z", 0.61)`.
pub fn mass_share(mode: &Value) -> Option<(&'static str, f64)> {
    let f = &mode["effective_mass_fraction"];
    ["X", "Y", "Z"]
        .into_iter()
        .enumerate()
        .filter_map(|(i, n)| f[i].as_f64().map(|v| (n, v)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// The line of one mode in the table: `Mode 1: 412 Hz, bending, 61 % of the mass along Z`.
pub fn mode_line(mode: &Value) -> String {
    let n = mode["number"].as_u64().unwrap_or(0);
    let hz = mode["frequency_hz"].as_f64().unwrap_or(f64::NAN);
    let kind = mode["kind"].as_str().unwrap_or("?");
    match mass_share(mode) {
        Some((axis, share)) if share >= 0.005 => format!(
            "Mode {n}: {} Hz, {kind}, {:.0} % of the mass along {axis}",
            sig(hz, 4),
            100.0 * share
        ),
        _ => format!("Mode {n}: {} Hz, {kind}", sig(hz, 4)),
    }
}

/// The line under the table: the mass, the supports and the model.
pub fn model_line(r: &Value) -> String {
    let p = &r["part"];
    let supports = p["supports"].as_array().map_or(0, Vec::len);
    format!(
        "{} of {}, {} mm long, {} kg; {} support{}, {} pieces.",
        p["body"].as_str().unwrap_or("The body"),
        p["material"].as_str().unwrap_or("?"),
        sig(p["length_mm"].as_f64().unwrap_or(0.0), 4),
        sig(r["total_mass_kg"].as_f64().unwrap_or(0.0), 3),
        supports,
        if supports == 1 { "" } else { "s" },
        p["segments"].as_u64().unwrap_or(0),
    )
}

/// The text of Save report: what was worked out, every mode, the warnings and the disclaimer.
pub fn report_text(r: &Value, document: &str) -> String {
    let mut out = String::new();
    out.push_str("Natural frequencies\n");
    out.push_str(&format!("{DISCLAIMER}.\n\n"));
    out.push_str(&format!("Document: {document}\n"));
    if r["source"] == "part" {
        out.push_str(&format!("Model: {}\n", model_line(r)));
    }
    if let Some(m) = r["method"].as_str() {
        out.push_str(&format!("Method: {m}\n"));
    }
    out.push('\n');
    out.push_str("Mode  Frequency (Hz)  Period (s)  Kind      Mass share X / Y / Z (%)\n");
    for m in r["modes"].as_array().into_iter().flatten() {
        let f = &m["effective_mass_fraction"];
        let share = |i: usize| 100.0 * f[i].as_f64().unwrap_or(0.0);
        out.push_str(&format!(
            "{:<4}  {:>14}  {:>10}  {:<8}  {:.1} / {:.1} / {:.1}\n",
            m["number"].as_u64().unwrap_or(0),
            sig(m["frequency_hz"].as_f64().unwrap_or(f64::NAN), 5),
            sig(m["period_s"].as_f64().unwrap_or(f64::NAN), 4),
            m["kind"].as_str().unwrap_or("?"),
            share(0),
            share(1),
            share(2),
        ));
    }
    let warnings: Vec<&str> = r["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !warnings.is_empty() {
        out.push_str("\nWarnings:\n");
        for w in warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }
    if let Some(n) = r["note"].as_str() {
        out.push_str(&format!("\n{n}\n"));
    }
    out
}

fn button(ui: &mut egui::Ui, label: &str, tip: &str, enabled: bool, why: Option<&str>) -> bool {
    let b = ui.add_enabled(enabled, egui::Button::new(label));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    crate::tips::on(b, tip, label, if enabled { None } else { why }).clicked()
}

fn labelled(ui: &mut egui::Ui, text: &str, rich: RichText) {
    let l = ui.label(rich);
    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
}

impl Shell {
    /// The Frequencies button: open the window for the part in front.
    pub fn frequency_open(&mut self) {
        let part = self.docs.get(self.active).filter(|d| {
            !self.home && d.session && d.session_kind == Some(DocKind::Part) && d.id.is_some()
        });
        let (Some(d), Some(_)) = (part, &self.live) else {
            self.status = "Frequencies: open a part first".into();
            return;
        };
        let doc = d.id.clone();
        if self.stress.freq.doc != doc {
            self.stress.freq.result = None;
            self.stress.freq.error = None;
            self.stress.freq.report = None;
            self.stress.freq.mode = 0;
        }
        self.stress.freq.doc = doc;
        self.stress.freq.open = true;
        self.frequency_attach(true);
        self.status = format!("Frequencies: {DISCLAIMER}");
    }

    /// The supports are the stress check's: its state is made to work on the window's part (the
    /// Stress check window of another part closes) and, when `ask` or when it moved, its setup is
    /// asked for.
    fn frequency_attach(&mut self, ask: bool) {
        let doc = self.stress.freq.doc.clone();
        let moved = self.stress.doc != doc;
        if moved {
            self.stress.result = None;
            self.stress.overlay = None;
            self.stress.error = None;
            self.stress.body = None;
            self.stress.all_bodies = false;
            self.stress.report = None;
            self.stress.setup = None;
            self.stress.open = false;
            self.stress.doc = doc.clone();
        }
        if (ask || moved)
            && let (Some(l), Some(id)) = (&self.live, doc)
        {
            if self.stress.materials.is_empty() {
                l.command("analysis.materials", json!({}));
            }
            l.command("analysis.setup", json!({"doc": id}));
        }
    }

    fn frequency_send(&mut self, name: &str, mut args: Value) {
        let Some(doc) = self.stress.freq.doc.clone() else {
            return;
        };
        args["doc"] = json!(doc);
        if let Some(l) = &self.live {
            l.command(name, args.clone());
            if name == "analysis.frequency" {
                self.stress.freq.busy = true;
            }
            self.stress.freq.last = Some((name.to_owned(), args));
        }
    }

    /// The supports of the stress-check setup, as a key to tell whether they changed.
    fn frequency_supports_key(&self) -> Option<String> {
        self.stress
            .setup
            .as_ref()
            .map(|s| s["supports"].to_string())
    }

    /// The answer of `analysis.frequency`.
    pub fn frequency_answered(&mut self, result: &Value) {
        let f = &mut self.stress.freq;
        f.busy = false;
        f.answers += 1;
        if result["ok"] == json!(true) {
            let r = result["result"].clone();
            let count = r["modes"].as_array().map_or(0, Vec::len);
            f.mode = f.mode.min(count.saturating_sub(1));
            f.error = None;
            f.result = Some(r);
            self.status = match self
                .stress
                .freq
                .result
                .as_ref()
                .and_then(|r| r["modes"][0]["frequency_hz"].as_f64())
            {
                Some(hz) => format!(
                    "Frequencies: the lowest is {} Hz ({DISCLAIMER})",
                    sig(hz, 4)
                ),
                None => "Frequencies: no mode with stiffness was found".to_owned(),
            };
        } else {
            f.result = None;
            let m = result["error"]["message"]
                .as_str()
                .unwrap_or("The command failed.");
            f.error = Some(
                match result["error"]["hint"].as_str().filter(|h| !h.is_empty()) {
                    Some(h) => format!("{m} {h}"),
                    None => m.to_owned(),
                },
            );
        }
    }

    /// Whether the part the window works on is the document in front.
    pub fn frequency_in_front(&self) -> bool {
        !self.home
            && self.stress.freq.doc.is_some()
            && self.docs.get(self.active).and_then(|d| d.id.clone()) == self.stress.freq.doc
    }

    /// Close the window (its Close button, Esc).
    pub fn frequency_close(&mut self) {
        self.stress.freq.open = false;
        if self.status.starts_with("Frequencies:") {
            self.status.clear();
        }
    }

    /// Whether the result in the window still belongs to the model and the supports in front.
    fn frequency_fresh(&self) -> bool {
        let bodies: Vec<(u32, u64)> = self
            .docs
            .get(self.active)
            .map(|d| d.bodies.iter().map(|b| (b.id, b.revision)).collect())
            .unwrap_or_default();
        self.stress.freq.made_for == bodies
            && self.stress.freq.supports_run == self.frequency_supports_key()
    }

    /// The mode shape over the 3D view: the edges of the bodies moved by the chosen mode (swinging
    /// while Animate is on), each piece coloured by how far it moves, and the beam's line.
    pub fn frequency_overlay(&mut self, ui: &mut egui::Ui, rect: Rect, i: usize) {
        if i != self.active {
            return;
        }
        self.stress.freq.painted = 0;
        self.stress.freq.far_point = None;
        let f = &self.stress.freq;
        let same_doc = self.docs.get(i).and_then(|d| d.id.clone()) == f.doc;
        if !f.open || !f.show_shape || !same_doc || f.busy || !self.frequency_fresh() {
            return;
        }
        let Some(shape) = f.result.as_ref().and_then(|r| ModeShape::of(r, f.mode)) else {
            return;
        };
        let swing = if f.animate {
            let t = ui.ctx().input(|inp| inp.time);
            ui.ctx().request_repaint();
            swing_at(t)
        } else {
            1.0
        };
        let cam = self.docs[i].camera;
        let px = |p: V3| -> Option<Pos2> {
            let (x, y, _) = cam.project(p, f64::from(rect.width()), f64::from(rect.height()))?;
            Some(Pos2::new(rect.min.x + x as f32, rect.min.y + y as f32))
        };
        // every edge point with its movement; the largest movement sets the scale
        let mut lines: Vec<Vec<(V3, V3)>> = Vec::new();
        let mut largest: f64 = 0.0;
        for b in &self.docs[i].bodies {
            for e in &b.edges {
                let line: Vec<(V3, V3)> = e
                    .iter()
                    .filter_map(|p| shape.movement_at(*p).map(|d| (*p, d)))
                    .collect();
                for (_, d) in &line {
                    largest = largest.max(dot(*d, *d).sqrt());
                }
                lines.push(line);
            }
        }
        let beam: Vec<(V3, V3)> = shape
            .nodes
            .iter()
            .zip(&shape.shape)
            .map(|(p, s)| (*p, [s[0], s[1], s[2]]))
            .collect();
        for (_, d) in &beam {
            largest = largest.max(dot(*d, *d).sqrt());
        }
        if largest.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return;
        }
        let reach = f.amplitude / 100.0 * shape.size();
        let k = swing * reach / largest;
        let moved = |p: V3, d: V3| [p[0] + k * d[0], p[1] + k * d[1], p[2] + k * d[2]];
        let painter = ui.painter_at(rect);
        let mut painted = 0;
        let mut far: Option<(f64, Pos2)> = None;
        for line in &lines {
            for w in line.windows(2) {
                let ((p0, d0), (p1, d1)) = (w[0], w[1]);
                let (Some(a), Some(b)) = (px(moved(p0, d0)), px(moved(p1, d1))) else {
                    continue;
                };
                let m0 = dot(d0, d0).sqrt();
                if far.is_none_or(|(m, _)| m0 > m) {
                    far = Some((m0, a));
                }
                let t = 0.5 * (dot(d0, d0).sqrt() + dot(d1, d1).sqrt()) / largest;
                painter.line_segment(
                    [a, b],
                    egui::Stroke::new(2.0, tint(movement_colour(t), 235)),
                );
                painted += 1;
            }
        }
        // the beam's line, the model the frequencies come from
        let ink = crate::theme::tokens_of(ui).text_muted;
        for e in &shape.elements {
            let (p0, d0) = beam[e[0]];
            let (p1, d1) = beam[e[1]];
            if let (Some(a), Some(b)) = (px(moved(p0, d0)), px(moved(p1, d1))) {
                painter.line_segment([a, b], egui::Stroke::new(1.0, ink));
            }
        }
        let fr = &mut self.stress.freq;
        fr.painted = painted;
        fr.swing = swing;
        fr.far_point = far.map(|(_, p)| p);
    }

    /// The scale of the drawn shape: still (blue) to moves most (red).
    fn frequency_legend(ui: &mut egui::Ui) {
        let w = 220.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 12.0), egui::Sense::hover());
        let steps = 40;
        for k in 0..steps {
            let t = f64::from(k) / f64::from(steps - 1);
            let x0 = rect.min.x + w * k as f32 / steps as f32;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    Pos2::new(x0, rect.min.y),
                    Pos2::new(x0 + w / steps as f32 + 0.5, rect.max.y),
                ),
                0.0,
                tint(movement_colour(t), 255),
            );
        }
        resp.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Label,
                true,
                "Movement scale: blue keeps still, red moves most",
            )
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Keeps still").small());
            ui.add_space(110.0);
            ui.label(RichText::new("Moves most").small());
        });
    }

    /// The window. Like the Stress check it belongs to its part: hidden while another document
    /// (or Home) is in front.
    pub fn frequency_ui(&mut self, ctx: &egui::Context) {
        if !self.stress.freq.open || !self.frequency_in_front() {
            self.stress.freq.window_rect = None;
            return;
        }
        self.frequency_attach(false);
        let mut close = false;
        let mut save = false;
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let face_point = self
            .docs
            .get(self.active)
            .filter(|d| d.face_selected())
            .and_then(|d| d.element_point());
        let fresh = self.frequency_fresh();
        let supports = self
            .stress
            .setup
            .as_ref()
            .map(|s| s["supports"].as_array().map_or(0, Vec::len));
        let material = self
            .stress
            .setup
            .as_ref()
            .and_then(|s| s["material_used"].as_str().map(str::to_owned));
        let materials = self.stress.materials.clone();
        let keep = self.view_window_keep();
        let opening = self.stress.freq.window_rect.is_none();
        let guess = self
            .stress
            .freq
            .window_rect
            .map_or(WINDOW_GUESS, |r| r.height())
            .min(keep.height());
        let (window, _) = self.at_view_right_fitting(
            ctx,
            egui::Window::new(TITLE),
            egui::Id::new(WINDOW),
            guess,
            opening,
        );
        let window = window.resizable(false).default_width(WIDTH);
        let purpose = crate::dialogshell::purpose_of(TITLE).filter(|_| keep.height() >= 420.0);
        let head = crate::dialogshell::Head::new(TITLE).purpose(purpose);
        let busy = self.stress.freq.busy;
        let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW), window, &head, |ui| {
            ui.set_width(WIDTH);
            let line = ui.spacing().interact_size.y;
            let gap = ui.spacing().item_spacing.y;
            let below = crate::dialogshell::footer_height(ui)
                + ui.spacing().window_margin.sum().y
                + 2.0 * crate::theme::stroke::HAIRLINE
                + gap;
            let room =
                (keep.height() - crate::dialogshell::title_height(ui, purpose.is_some()) - below)
                    .max(3.0 * line);
            let f = &mut self.stress.freq;
            egui::ScrollArea::vertical()
                .id_salt("frequency-window-scroll")
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(WIDTH - ui.spacing().scroll.allocated_width());
                    let k = crate::theme::tokens_of(ui);
                    labelled(ui, DISCLAIMER, RichText::new(DISCLAIMER).strong().color(k.warning));
                    labelled(ui, MODEL_WORDS, RichText::new(MODEL_WORDS).weak().small());
                    ui.separator();
                    // the material: the stress check's, chosen here as well
                    ui.horizontal(|ui| {
                        ui.label("Material");
                        let now = material.clone().unwrap_or_else(|| "(choose one)".to_owned());
                        let r = egui::ComboBox::from_id_salt("frequency-material")
                            .selected_text(now)
                            .show_ui(ui, |ui| {
                                for m in &materials {
                                    if ui.selectable_label(material.as_deref() == Some(m), m).clicked() {
                                        send.push((
                                            "analysis.set_options",
                                            json!({"material": m}),
                                        ));
                                    }
                                }
                            });
                        r.response.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::ComboBox, true, "Beam material")
                        });
                        crate::tips::on(r.response, "freq:Material", "Material", None);
                    });
                    // the supports: the stress check's, or added here on a selected face
                    let held = match supports {
                        None => "Supports: waiting for the setup".to_owned(),
                        Some(0) => "No support yet: the part would float free.".to_owned(),
                        Some(1) => "1 support (shared with the Stress check).".to_owned(),
                        Some(n) => format!("{n} supports (shared with the Stress check)."),
                    };
                    let colour = if supports == Some(0) { k.warning } else { k.text };
                    labelled(ui, &held, RichText::new(held.as_str()).color(colour));
                    ui.horizontal(|ui| {
                        for (label, key, kind) in [
                            ("Fix selected face", "freq:Fix selected face", "fixed"),
                            ("Pin selected face", "freq:Pin selected face", "pinned"),
                        ] {
                            if button(
                                ui,
                                label,
                                key,
                                face_point.is_some() && !busy,
                                Some("Select a face in the 3D view first."),
                            ) && let Some(p) = face_point
                            {
                                send.push((
                                    "analysis.add_support",
                                    json!({"kind": kind, "face": {"near": p}}),
                                ));
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Modes");
                        let s = crate::theme::paint::slider(
                            ui,
                            egui::Slider::new(&mut f.modes, 1..=MAX_MODES),
                        );
                        s.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Modes"));
                        crate::tips::on(s, "freq:Modes", "Modes", None);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Pieces");
                        let s = crate::theme::paint::slider(
                            ui,
                            egui::Slider::new(&mut f.pieces, PIECES),
                        );
                        s.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Pieces"));
                        crate::tips::on(s, "freq:Pieces", "Pieces", None);
                    });
                    if let Some(e) = &f.error {
                        labelled(ui, e, RichText::new(e.as_str()).color(k.danger));
                    }
                    let Some(r) = f.result.clone() else {
                        return;
                    };
                    ui.separator();
                    let modes = r["modes"].as_array().cloned().unwrap_or_default();
                    if modes.is_empty() {
                        let t = "No mode with stiffness was found: is the part held?";
                        labelled(ui, t, RichText::new(t).color(k.warning));
                    }
                    for (n, m) in modes.iter().enumerate() {
                        let text = mode_line(m);
                        let row = crate::theme::paint::selectable_row(ui, f.mode == n, text.as_str());
                        let on = f.mode == n;
                        row.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, on, &text)
                        });
                        if crate::tips::on(row, "freq:Mode", &text, None).clicked() {
                            f.mode = n;
                        }
                    }
                    if r["source"] == "part" {
                        let t = model_line(&r);
                        labelled(ui, &t, RichText::new(t.as_str()).small());
                    }
                    if r["rigid_modes"].as_u64().unwrap_or(0) > 0 {
                        let t = format!(
                            "{} free movement{} left out: the supports do not hold the part in every direction.",
                            r["rigid_modes"],
                            if r["rigid_modes"] == 1 { "" } else { "s" }
                        );
                        labelled(ui, &t, RichText::new(t.as_str()).color(k.warning).small());
                    }
                    for w in r["warnings"].as_array().into_iter().flatten() {
                        if let Some(w) = w.as_str() {
                            labelled(ui, w, RichText::new(w).weak().small());
                        }
                    }
                    if !fresh {
                        let t = "The model or its supports have changed since: press Run again.";
                        labelled(ui, t, RichText::new(t).color(k.warning));
                    }
                    ui.separator();
                    let c = crate::theme::paint::checkbox(ui, &mut f.show_shape, "Show mode shape");
                    let on = f.show_shape;
                    c.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, on, "Show mode shape")
                    });
                    crate::tips::on(c, "freq:Show mode shape", "Show mode shape", None);
                    let c = crate::theme::paint::checkbox(ui, &mut f.animate, "Animate");
                    let on = f.animate;
                    c.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Animate"));
                    crate::tips::on(c, "freq:Animate", "Animate", None);
                    ui.horizontal(|ui| {
                        ui.label("Swing");
                        let s = crate::theme::paint::slider(
                            ui,
                            egui::Slider::new(&mut f.amplitude, 1.0..=30.0).suffix(" %"),
                        );
                        s.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Slider, true, "Amplitude")
                        });
                        crate::tips::on(s, "freq:Amplitude", "Amplitude", None);
                    });
                    Self::frequency_legend(ui);
                    if let Some(p) = &f.report {
                        let t = format!("Report saved: {p}");
                        labelled(ui, &t, RichText::new(t.as_str()).weak().small());
                    }
                });
            let f = &mut self.stress.freq;
            crate::dialogshell::footer(ui, None, |ui| {
                let label = if busy { "Working..." } else { "Run" };
                let r = crate::dialogshell::primary_button(ui, label, !busy);
                if crate::tips::on(r, "freq:Run", label, None).clicked() && !busy {
                    let mut args = json!({"modes": f.modes, "elements_per_member": f.pieces});
                    if let Some(b) = &self.stress.body {
                        args["body"] = json!(b);
                    }
                    send.push(("analysis.frequency", args));
                }
                if button(ui, "Close", "freq:Close", true, None) {
                    close = true;
                }
                if button(
                    ui,
                    "Save report",
                    "freq:Save report",
                    !busy && f.result.is_some(),
                    Some("Run first."),
                ) {
                    save = true;
                }
            });
        });
        self.stress.freq.window_rect = shown.rect;
        for (name, args) in send {
            if name == "analysis.frequency" {
                self.stress.freq.made_for = self
                    .docs
                    .get(self.active)
                    .map(|d| d.bodies.iter().map(|b| (b.id, b.revision)).collect())
                    .unwrap_or_default();
                self.stress.freq.supports_run = self.frequency_supports_key();
                self.frequency_send(name, args);
            } else {
                // a support goes into the stress check's setup: its answer comes back there
                self.stress_send(name, args);
            }
        }
        if save {
            self.stress.report_for = crate::analysisui::ReportFor::Frequency;
            self.ask_file(crate::files::Purpose::ExportAnalysis);
        }
        if close {
            self.frequency_close();
        }
    }
}

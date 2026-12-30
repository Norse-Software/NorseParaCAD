//! The shape-analysis windows of the Inspect tab: **Draft Analysis**, **Curvature**, **Min Radius**
//! and **Wall Thickness**. Each is a floating window at the right of the 3D view, in the manner
//! of Section Analysis: the model stays in sight and is painted over with the result, and
//! closing the window takes the colours away. Everything a window does is one of the read-only
//! `inspect.*` commands (the same an agent gives); nothing is worked out here except the colour of
//! a value and, for the zebra stripes, where the stripes fall for the view.
//!
//! Nothing here changes the document: no undo step, not marked as changed, and the settings of a
//! window (direction, thresholds, mode) belong to the session, like the settings of the cut in
//! Section Analysis. They are not saved in the file.
//!
//! **Zebra** is worked out here on the CPU, not in the viewport shader: for every vertex of the
//! tessellation the reflected view ray gives a stripe coordinate (`sf_analysis::inspect::curve::
//! zebra_coordinate`), and the overlay is painted as a textured triangle mesh whose texture is
//! the stripes (repeating), so the stripe edges are sharp to the pixel while the coordinate is
//! interpolated between the vertices. This keeps the render pipeline untouched and works with the
//! software renderer too.

use eframe::egui::{
    self, Color32, Pos2, Rect, RichText, TextureHandle, TextureOptions, WidgetInfo, WidgetType,
};
use serde_json::{Value, json};
use sf_core::model::DocKind;

use crate::shell::Shell;

/// The id of the windows, for tests.
pub const WINDOW: &str = "inspect_window";

/// The pull directions of the draft window: what the person reads and the axis the command takes.
pub const PULLS: &[(&str, &str)] = &[
    ("+Z (up)", "z"),
    ("-Z (down)", "-z"),
    ("+X", "x"),
    ("-X", "-x"),
    ("+Y", "y"),
    ("-Y", "-y"),
];

/// What the curvature window can show: what the person reads and the word the command takes.
pub const CURVATURE_MODES: &[(&str, &str)] = &[
    ("Gaussian", "gaussian"),
    ("Mean", "mean"),
    ("Radius", "radius"),
    ("Zebra stripes", "zebra"),
];

/// The directions the zebra stripes can run along.
pub const STRIPE_AXES: &[(&str, &str)] = &[("X", "x"), ("Y", "y"), ("Z", "z")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Draft,
    Curvature,
    Radius,
    Thickness,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Draft, Tool::Curvature, Tool::Radius, Tool::Thickness];

    /// The name of the ribbon button, which is the window's title too.
    pub fn title(self) -> &'static str {
        match self {
            Tool::Draft => "Draft Analysis",
            Tool::Curvature => "Curvature",
            Tool::Radius => "Min Radius",
            Tool::Thickness => "Wall Thickness",
        }
    }

    pub fn command(self) -> &'static str {
        match self {
            Tool::Draft => "inspect.draft",
            Tool::Curvature => "inspect.curvature",
            Tool::Radius => "inspect.min_radius",
            Tool::Thickness => "inspect.thickness",
        }
    }

    pub fn of_button(label: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.title() == label)
    }
}

// ---------------------------------------------------------------------------- the colours

const GREY: [u8; 3] = [150, 150, 150];
const RED: [u8; 3] = [220, 55, 55];
const GREEN: [u8; 3] = [70, 180, 100];
const BLUE: [u8; 3] = [70, 125, 230];

fn blend(a: [u8; 3], b: [u8; 3], f: f64) -> [u8; 3] {
    let f = f.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * f).round() as u8)
}

/// The colour of a draft angle: red below the required angle (not enough draft, or an undercut),
/// green from the required angle to the upper threshold, blue above it; grey with no value.
pub fn draft_colour(deg: Option<f64>, required: f64, max: f64) -> [u8; 3] {
    match deg.filter(|d| d.is_finite()) {
        None => GREY,
        Some(d) if d < required - 1e-9 => RED,
        Some(d) if d > max + 1e-9 => BLUE,
        Some(_) => GREEN,
    }
}

/// The ramp of a scale from 0 to 1: red, yellow, green, blue.
pub fn ramp(t: f64) -> [u8; 3] {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let stops = [RED, [240, 210, 60], GREEN, BLUE];
    let x = t * 3.0;
    let k = (x.floor() as usize).min(2);
    blend(stops[k], stops[k + 1], x - k as f64)
}

/// The colour of a signed curvature on a scale symmetric about zero (`m` is the largest size
/// shown): concave (negative) blue, flat green, convex (positive) red.
pub fn diverging(v: f64, m: f64) -> [u8; 3] {
    if !v.is_finite() || m.is_nan() || m <= 0.0 {
        return GREY;
    }
    let t = (v / m).clamp(-1.0, 1.0);
    if t < 0.0 {
        blend(GREEN, BLUE, -t)
    } else {
        blend(GREEN, RED, t)
    }
}

/// The colour of a radius on a logarithmic scale from the smallest (red) to the largest (blue).
pub fn log_ramp(r: f64, lo: f64, hi: f64) -> [u8; 3] {
    if r.is_nan() || r <= 0.0 || lo.is_nan() || lo <= 0.0 || hi <= lo {
        return if r > 0.0 { ramp(0.0) } else { GREY };
    }
    ramp(((r / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0))
}

/// The colour of a thickness: red at `lo` and below, blue at `hi` and above, linear between.
pub fn linear_ramp(v: f64, lo: f64, hi: f64) -> [u8; 3] {
    if hi <= lo {
        return ramp(0.0);
    }
    ramp((v - lo) / (hi - lo))
}

fn tint(c: [u8; 3], alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha)
}

// -------------------------------------------------------------------------- the overlay data

/// The triangles of the part with the values to paint, from an answer's `overlay`.
#[derive(Debug, Clone, Default)]
pub struct ViewOverlay {
    pub positions: Vec<[f64; 3]>,
    pub normals: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub triangle_face: Vec<u32>,
    pub node_values: Vec<Option<f64>>,
    pub triangle_values: Vec<Option<f64>>,
    /// The face, the place and the radius to mark (the smallest radius).
    pub highlight: Option<(usize, [f64; 3], f64)>,
}

fn v3(v: &Value) -> Option<[f64; 3]> {
    Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?])
}

/// The overlay in an answer of an `inspect.*` command.
pub fn overlay_from(r: &Value) -> Option<ViewOverlay> {
    let o = r.get("overlay")?;
    let positions = o["positions"]
        .as_array()?
        .iter()
        .map(v3)
        .collect::<Option<Vec<_>>>()?;
    let triangles = o["triangles"]
        .as_array()?
        .iter()
        .map(|t| {
            Some([
                u32::try_from(t[0].as_u64()?).ok()?,
                u32::try_from(t[1].as_u64()?).ok()?,
                u32::try_from(t[2].as_u64()?).ok()?,
            ])
        })
        .collect::<Option<Vec<_>>>()?;
    let list = |key: &str| -> Vec<Option<f64>> {
        o[key]
            .as_array()
            .map(|a| a.iter().map(Value::as_f64).collect())
            .unwrap_or_default()
    };
    Some(ViewOverlay {
        normals: o["normals"]
            .as_array()
            .map(|a| a.iter().filter_map(v3).collect())
            .unwrap_or_default(),
        triangle_face: o["triangle_face"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64().map(|n| n as u32))
                    .collect()
            })
            .unwrap_or_default(),
        node_values: list("node_values"),
        triangle_values: list("triangle_values"),
        highlight: o["highlight"]["face"].as_u64().and_then(|f| {
            Some((
                f as usize,
                v3(&o["highlight"]["at"])?,
                o["highlight"]["radius"].as_f64()?,
            ))
        }),
        positions,
        triangles,
    })
}

// ------------------------------------------------------------------------------- the state

pub struct InspectUi {
    /// The tool whose window is open.
    pub tool: Option<Tool>,
    /// The part the window works on.
    pub doc: Option<String>,
    // draft
    pub pull: usize,
    /// Pull along the normal of the face selected when it was chosen (a point on it).
    pub pull_face: Option<[f64; 3]>,
    pub two_sided: bool,
    pub required: f64,
    pub max: f64,
    // curvature
    pub mode: usize,
    pub stripes: u32,
    pub stripe_axis: usize,
    // min radius: list the faces below this (0: none)
    pub below: f64,
    // thickness
    pub min_wall: f64,
    /// The last answer (without its overlay) and the overlay.
    pub result: Option<Value>,
    pub overlay: Option<ViewOverlay>,
    /// The bodies (id, revision) the result was worked out for.
    pub made_for: Vec<(u32, u64)>,
    pub error: Option<String>,
    /// The command in flight.
    pub busy: Option<&'static str>,
    /// Something changed: ask again.
    pub pending: bool,
    pub show_map: bool,
    /// Triangles painted last time, for tests.
    pub painted: usize,
    /// The words of the markers drawn last time, for tests.
    pub marked: Vec<String>,
    /// The range of the stripe coordinate over the vertices painted last time (zebra), for tests.
    pub zebra_span: Option<(f32, f32)>,
    /// Answers taken, and the last command sent, for tests.
    pub answers: u64,
    pub last: Option<(String, Value)>,
    texture: Option<TextureHandle>,
}

impl Default for InspectUi {
    fn default() -> Self {
        InspectUi {
            tool: None,
            doc: None,
            pull: 0,
            pull_face: None,
            two_sided: false,
            required: 1.0,
            max: 90.0,
            mode: 0,
            stripes: 12,
            stripe_axis: 2,
            below: 0.0,
            min_wall: 2.0,
            result: None,
            overlay: None,
            made_for: Vec::new(),
            error: None,
            busy: None,
            pending: false,
            show_map: true,
            painted: 0,
            marked: Vec::new(),
            zebra_span: None,
            answers: 0,
            last: None,
            texture: None,
        }
    }
}

impl InspectUi {
    pub fn mode_word(&self) -> &'static str {
        CURVATURE_MODES[self.mode.min(CURVATURE_MODES.len() - 1)].1
    }

    /// The command and its arguments for the settings now.
    pub fn request(&self, tool: Tool, doc: &str) -> (String, Value) {
        let mut a = json!({"doc": doc, "overlay": true});
        match tool {
            Tool::Draft => {
                match self.pull_face {
                    Some(p) => a["face"] = json!({"near": p}),
                    None => a["axis"] = json!(PULLS[self.pull.min(PULLS.len() - 1)].1),
                }
                a["two_sided"] = json!(self.two_sided);
                a["required_deg"] = json!(self.required);
                a["max_deg"] = json!(self.max);
            }
            Tool::Curvature => {
                a["mode"] = json!(self.mode_word());
                a["stripes"] = json!(self.stripes);
                a["axis"] = json!(STRIPE_AXES[self.stripe_axis.min(2)].1);
            }
            Tool::Radius => {
                if self.below > 0.0 {
                    a["below"] = json!(self.below);
                }
            }
            Tool::Thickness => {
                if self.min_wall > 0.0 {
                    a["min_wall"] = json!(self.min_wall);
                }
            }
        }
        (tool.command().to_owned(), a)
    }
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn at_text(v: &Value) -> String {
    let c = |k: usize| v[k].as_f64().unwrap_or(0.0);
    format!("({:.1}, {:.1}, {:.1})", c(0), c(1), c(2))
}

/// A number with its sign and enough digits for a curvature.
pub fn curv_text(x: f64) -> String {
    if x == 0.0 {
        "0".to_owned()
    } else if x.abs() >= 0.01 {
        format!("{x:.3}")
    } else {
        format!("{x:.2e}")
    }
}

fn combo(
    ui: &mut egui::Ui,
    label: &str,
    tip: &str,
    selected: String,
    items: impl FnOnce(&mut egui::Ui),
) {
    let r = egui::ComboBox::from_id_salt(("inspect", label))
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

/// The length of the rail of a slider, points.
pub const SLIDER_WIDTH: f32 = 140.0;

fn slider(
    ui: &mut egui::Ui,
    label: &str,
    tip: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
) -> bool {
    ui.spacing_mut().slider_width = SLIDER_WIDTH;
    let r = crate::theme::paint::slider(
        ui,
        egui::Slider::new(value, range)
            .text(label)
            .suffix(suffix)
            .fixed_decimals(1),
    );
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, label));
    let changed = r.changed();
    crate::tips::on(r, tip, label, None);
    changed
}

fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str, tip: &str) -> bool {
    let r = crate::theme::paint::checkbox(ui, value, label);
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *value, label));
    let changed = r.changed();
    crate::tips::on(r, tip, label, None);
    changed
}

/// A bar of the ramp with the numbers at its ends.
fn legend_bar(ui: &mut egui::Ui, name: &str, colour: impl Fn(f64) -> [u8; 3], lo: &str, hi: &str) {
    let w = 220.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 14.0), egui::Sense::hover());
    let steps = 44;
    for k in 0..steps {
        let x0 = rect.min.x + w * k as f32 / steps as f32;
        let [r, g, b] = colour(f64::from(k) / f64::from(steps - 1));
        ui.painter().rect_filled(
            Rect::from_min_max(
                Pos2::new(x0, rect.min.y),
                Pos2::new(x0 + w / steps as f32 + 0.5, rect.max.y),
            ),
            0.0,
            Color32::from_rgb(r, g, b),
        );
    }
    let words = format!("{name} scale: {lo} to {hi}");
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &words));
    ui.horizontal(|ui| {
        ui.label(RichText::new(lo).small());
        ui.add_space(60.0);
        ui.label(RichText::new(hi).small());
    });
}

fn swatch(ui: &mut egui::Ui, colour: [u8; 3], text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        ui.painter().rect_filled(
            rect,
            2.0,
            Color32::from_rgb(colour[0], colour[1], colour[2]),
        );
        let l = ui.label(text);
        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    });
}

/// The most rows of a list in a window.
const ROWS: usize = 8;

fn rows(ui: &mut egui::Ui, items: &[Value], line: impl Fn(&Value) -> String) {
    for it in items.iter().take(ROWS) {
        let t = line(it);
        let l = ui.label(&t);
        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
    }
    if items.len() > ROWS {
        ui.label(RichText::new(format!("and {} more", items.len() - ROWS)).weak());
    }
}

impl Shell {
    fn inspect_bodies(&self) -> Vec<(u32, u64)> {
        self.docs
            .get(self.active)
            .map(|d| d.bodies.iter().map(|b| (b.id, b.revision)).collect())
            .unwrap_or_default()
    }

    /// An analysis button of the Inspect tab: open its window for the part in front, or (the
    /// same button again) close it. True if the name was one of these buttons.
    pub fn inspect_button(&mut self, name: &str) -> bool {
        let Some(tool) = Tool::of_button(name) else {
            return false;
        };
        if self.inspect.tool == Some(tool) {
            self.inspect_close();
            return true;
        }
        let part = self.docs.get(self.active).filter(|d| {
            !self.home && d.session && d.session_kind == Some(DocKind::Part) && d.id.is_some()
        });
        let (Some(d), Some(_)) = (part, &self.live) else {
            self.status = format!("{}: open a part first", tool.title());
            return true;
        };
        let doc = d.id.clone();
        if self.inspect.doc != doc || self.inspect.tool != Some(tool) {
            self.inspect.result = None;
            self.inspect.overlay = None;
            self.inspect.error = None;
            self.inspect.made_for.clear();
            self.inspect.busy = None;
        }
        self.inspect.doc = doc;
        self.inspect.tool = Some(tool);
        self.inspect.pending = true;
        self.status = format!("{}: nothing in the document is changed", tool.title());
        true
    }

    /// Close the window and take the colours off the model.
    pub fn inspect_close(&mut self) {
        let i = &mut self.inspect;
        i.tool = None;
        i.result = None;
        i.overlay = None;
        i.error = None;
        i.pending = false;
        i.painted = 0;
        i.marked.clear();
    }

    /// The answers of the `inspect.*` commands. `true`: nothing more to do with it.
    pub fn inspect_answered(&mut self, name: &str, result: &Value) -> bool {
        if !name.starts_with("inspect.") {
            return false;
        }
        if self.inspect.busy == Some(name_static(name)) {
            self.inspect.busy = None;
        }
        // an answer for a window that was closed or changed meanwhile
        let Some(tool) = self.inspect.tool.filter(|t| t.command() == name) else {
            return true;
        };
        self.inspect.answers += 1;
        self.inspect.made_for = self.inspect_bodies();
        if result["ok"] == json!(true) {
            let r = &result["result"];
            self.inspect.overlay = overlay_from(r);
            let mut res = r.clone();
            if let Some(o) = res.as_object_mut() {
                o.remove("overlay");
            }
            self.status = format!("{}: {}", tool.title(), summary(tool, &res));
            self.inspect.result = Some(res);
            self.inspect.error = None;
        } else {
            let m = result["error"]["message"]
                .as_str()
                .unwrap_or("The command failed.");
            self.inspect.error = Some(
                match result["error"]["hint"].as_str().filter(|h| !h.is_empty()) {
                    Some(h) => format!("{m} {h}"),
                    None => m.to_owned(),
                },
            );
            self.inspect.result = None;
            self.inspect.overlay = None;
        }
        true
    }

    /// Send the request when something changed or the model did.
    fn inspect_tick(&mut self) {
        let Some(tool) = self.inspect.tool else {
            return;
        };
        let Some(doc) = self.inspect.doc.clone() else {
            return;
        };
        let in_front = self.docs.get(self.active).and_then(|d| d.id.clone()) == Some(doc.clone());
        if !in_front || self.inspect.busy.is_some() {
            return;
        }
        let stale = self.inspect.answers > 0
            && !self.inspect.made_for.is_empty()
            && self.inspect.made_for != self.inspect_bodies();
        if !self.inspect.pending && !stale {
            return;
        }
        let Some(live) = &self.live else {
            return;
        };
        let (name, args) = self.inspect.request(tool, &doc);
        live.command(&name, args.clone());
        self.inspect.busy = Some(name_static(&name));
        self.inspect.last = Some((name, args));
        self.inspect.pending = false;
    }

    /// The colours over the 3D view of the part in front.
    pub fn inspect_overlay(&mut self, ui: &mut egui::Ui, rect: Rect, i: usize) {
        if i != self.active {
            return;
        }
        self.inspect.painted = 0;
        self.inspect.marked.clear();
        self.inspect.zebra_span = None;
        let same_doc = self.docs.get(i).and_then(|d| d.id.clone()) == self.inspect.doc;
        let fresh = self.inspect.made_for == self.inspect_bodies();
        let Some(tool) = self.inspect.tool else {
            return;
        };
        if !self.inspect.show_map || !fresh || !same_doc {
            return;
        }
        let Some(o) = self.inspect.overlay.take() else {
            return;
        };
        let cam = self.docs[i].camera;
        let eye = cam.camera(1.0, 2.0).eye;
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let px = |p: [f64; 3]| -> Option<Pos2> {
            let (x, y, _) = cam.project(p, w, h)?;
            Some(Pos2::new(rect.min.x + x as f32, rect.min.y + y as f32))
        };
        let screen: Vec<Option<Pos2>> = o.positions.iter().map(|p| px(*p)).collect();
        let res = self.inspect.result.clone().unwrap_or(Value::Null);
        let st = &self.inspect;
        // how to colour
        let mode = st.mode_word();
        let zebra = tool == Tool::Curvature && mode == "zebra";
        let range = |key: &str| -> (f64, f64) {
            let r = &res["ranges"][key];
            (
                r["min"].as_f64().unwrap_or(0.0),
                r["max"].as_f64().unwrap_or(1.0),
            )
        };
        let (g_lo, g_hi) = range("gaussian");
        let (m_lo, m_hi) = range("mean");
        let (r_lo, r_hi) = range("radius");
        let (t_lo, t_hi) = (
            num(&res["min_thickness"]).unwrap_or(0.0),
            num(&res["max_thickness"]).unwrap_or(1.0),
        );
        let radius_lo = num(&res["min_radius"]).unwrap_or(1.0);
        let radius_hi = res["faces"]
            .as_array()
            .map(|f| {
                f.iter()
                    .filter_map(|x| num(&x["radius"]))
                    .fold(radius_lo, f64::max)
            })
            .unwrap_or(radius_lo);
        let colour_node = |v: Option<f64>| -> Option<[u8; 3]> {
            match tool {
                Tool::Draft => Some(draft_colour(v, st.required, st.max)),
                Tool::Curvature => match mode {
                    "gaussian" => v.map(|x| diverging(x, g_lo.abs().max(g_hi.abs()))),
                    "mean" => v.map(|x| diverging(x, m_lo.abs().max(m_hi.abs()))),
                    "radius" => Some(v.map_or(GREY, |x| log_ramp(x, r_lo, r_hi))),
                    _ => None,
                },
                _ => None,
            }
        };
        let colour_tri = |v: Option<f64>| -> Option<[u8; 3]> {
            let v = v?;
            match tool {
                Tool::Radius => Some(log_ramp(v, radius_lo, radius_hi.max(radius_lo * 4.0))),
                Tool::Thickness => {
                    let lo = if st.min_wall > 0.0 {
                        st.min_wall.min(t_hi)
                    } else {
                        t_lo
                    };
                    Some(if v < st.min_wall - 1e-9 && st.min_wall > 0.0 {
                        RED
                    } else {
                        linear_ramp(v, lo.max(t_lo), t_hi.max(lo + 1e-9))
                    })
                }
                _ => None,
            }
        };
        let view = |p: Pos2| -> [f64; 3] {
            cam.ray(
                f64::from(p.x - rect.min.x),
                f64::from(p.y - rect.min.y),
                w,
                h,
            )
            .1
        };
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let stripe_axis: [f64; 3] = match STRIPE_AXES[st.stripe_axis.min(2)].1 {
            "x" => [1.0, 0.0, 0.0],
            "y" => [0.0, 1.0, 0.0],
            _ => [0.0, 0.0, 1.0],
        };
        let stripes = f64::from(st.stripes);
        let hot_face = o.highlight.map(|h| h.0 as u32);
        let mut mesh = egui::Mesh::default();
        let mut stripe_mesh = egui::Mesh::default();
        let mut span: Option<(f32, f32)> = None;
        let mut painted = 0;
        for (t, tri) in o.triangles.iter().enumerate() {
            let ids = tri.map(|k| k as usize);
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
            if zebra {
                if o.normals.len() != o.positions.len() {
                    continue;
                }
                painted += 1;
                for (k, pos) in ids.iter().zip(&pts) {
                    let coordinate = sf_analysis::inspect::curve::zebra_coordinate_along(
                        view(*pos),
                        o.normals[*k],
                        stripe_axis,
                        stripes,
                    ) as f32;
                    span = Some(span.map_or((coordinate, coordinate), |s| {
                        (s.0.min(coordinate), s.1.max(coordinate))
                    }));
                    stripe_mesh.vertices.push(egui::epaint::Vertex {
                        pos: *pos,
                        uv: Pos2::new(coordinate, 0.5),
                        color: Color32::from_white_alpha(215),
                    });
                }
                let base = stripe_mesh.vertices.len() as u32 - 3;
                stripe_mesh.indices.extend([base, base + 1, base + 2]);
                continue;
            }
            let alpha = match hot_face {
                Some(f) if o.triangle_face.get(t) != Some(&f) => 120,
                _ => 215,
            };
            let colours: Option<[Color32; 3]> = if o.triangle_values.is_empty() {
                let mut cs = [Color32::TRANSPARENT; 3];
                let mut any = false;
                for (slot, k) in cs.iter_mut().zip(ids) {
                    let v = o.node_values.get(k).copied().flatten();
                    if let Some(c) = colour_node(v) {
                        *slot = tint(c, alpha);
                        any = true;
                    }
                }
                any.then_some(cs)
            } else {
                colour_tri(o.triangle_values.get(t).copied().flatten()).map(|c| [tint(c, alpha); 3])
            };
            let Some(colours) = colours else {
                continue;
            };
            painted += 1;
            for (pos, color) in pts.iter().zip(colours) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *pos,
                    uv: egui::epaint::WHITE_UV,
                    color,
                });
            }
            let base = mesh.vertices.len() as u32 - 3;
            mesh.indices.extend([base, base + 1, base + 2]);
        }
        let painter = ui.painter_at(rect);
        if !mesh.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
        if !stripe_mesh.is_empty() {
            let tex = match &self.inspect.texture {
                Some(t) => t.id(),
                None => {
                    let t = stripe_texture(ui.ctx());
                    let id = t.id();
                    self.inspect.texture = Some(t);
                    id
                }
            };
            stripe_mesh.texture_id = tex;
            painter.add(egui::Shape::mesh(stripe_mesh));
        }
        // the place of the smallest radius
        let mut marked = Vec::new();
        if let Some((_, at, radius)) = o.highlight
            && let Some(p) = px(at)
        {
            painter.circle_stroke(p, 8.0, egui::Stroke::new(3.0, Color32::BLACK));
            painter.circle_stroke(p, 8.0, egui::Stroke::new(1.5, Color32::WHITE));
            let words = format!("min radius {radius:.2} mm");
            painter.text(
                p + egui::vec2(12.0, 10.0),
                egui::Align2::LEFT_TOP,
                &words,
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
            marked.push(words);
        }
        // the thinnest place
        if tool == Tool::Thickness
            && let Some(p) = res["min"]["at"]
                .as_array()
                .and_then(|_| v3(&res["min"]["at"]))
                .and_then(px)
            && let Some(t) = num(&res["min_thickness"])
        {
            painter.circle_stroke(p, 8.0, egui::Stroke::new(3.0, Color32::BLACK));
            painter.circle_stroke(p, 8.0, egui::Stroke::new(1.5, Color32::WHITE));
            let words = format!("thinnest {t:.2} mm");
            painter.text(
                p + egui::vec2(12.0, 10.0),
                egui::Align2::LEFT_TOP,
                &words,
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
            marked.push(words);
        }
        self.inspect.overlay = Some(o);
        self.inspect.painted = painted;
        self.inspect.marked = marked;
        self.inspect.zebra_span = span;
    }

    /// The window of the tool that is open.
    pub fn inspect_ui(&mut self, ctx: &egui::Context) {
        self.inspect_tick();
        let Some(tool) = self.inspect.tool else {
            return;
        };
        let face_point = self
            .docs
            .get(self.active)
            .filter(|d| d.face_selected())
            .and_then(|d| d.element_point());
        let in_front = self.docs.get(self.active).and_then(|d| d.id.clone()) == self.inspect.doc;
        let busy = self.inspect.busy.is_some();
        let mut open = true;
        let mut changed = false;
        let window = self.at_view_right(egui::Window::new(tool.title()));
        window
            .id(egui::Id::new((WINDOW, tool.title())))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(300.0)
            .show(ctx, |ui| {
                ui.set_width(300.0);
                if !in_front {
                    ui.label(
                        RichText::new("The part this window looks at is not in front.").weak(),
                    );
                }
                let st = &mut self.inspect;
                match tool {
                    Tool::Draft => {
                        ui.horizontal(|ui| {
                            ui.label("Pull direction");
                            let now = match st.pull_face {
                                Some(p) => format!("Face at {}", at_text(&json!(p))),
                                None => PULLS[st.pull.min(PULLS.len() - 1)].0.to_owned(),
                            };
                            combo(ui, "Pull direction", "inspect:Pull direction", now, |ui| {
                                for (k, (name, _)) in PULLS.iter().enumerate() {
                                    if ui
                                        .selectable_label(
                                            st.pull_face.is_none() && st.pull == k,
                                            *name,
                                        )
                                        .clicked()
                                    {
                                        st.pull = k;
                                        st.pull_face = None;
                                        changed = true;
                                    }
                                }
                            });
                        });
                        if button(
                            ui,
                            "Use selected face",
                            "inspect:Use selected face",
                            in_front && face_point.is_some(),
                            Some("Select a face in the 3D view first."),
                        ) {
                            st.pull_face = face_point;
                            changed = true;
                        }
                        changed |= checkbox(
                            ui,
                            &mut st.two_sided,
                            "Pull both ways",
                            "inspect:Pull both ways",
                        );
                        let mut req = st.required;
                        if slider(
                            ui,
                            "Required draft",
                            "inspect:Required draft",
                            &mut req,
                            0.0..=45.0,
                            " deg",
                        ) {
                            st.required = req;
                            st.max = st.max.max(req);
                            changed = true;
                        }
                        let mut max = st.max;
                        if slider(
                            ui,
                            "Upper limit",
                            "inspect:Upper limit",
                            &mut max,
                            0.0..=90.0,
                            " deg",
                        ) {
                            st.max = max;
                            st.required = st.required.min(max);
                            changed = true;
                        }
                    }
                    Tool::Curvature => {
                        ui.horizontal(|ui| {
                            ui.label("Show");
                            combo(
                                ui,
                                "Curvature mode",
                                "inspect:Curvature mode",
                                CURVATURE_MODES[st.mode.min(3)].0.to_owned(),
                                |ui| {
                                    for (k, (name, _)) in CURVATURE_MODES.iter().enumerate() {
                                        if ui.selectable_label(st.mode == k, *name).clicked() {
                                            st.mode = k;
                                            changed = true;
                                        }
                                    }
                                },
                            );
                        });
                        if st.mode_word() == "zebra" {
                            let mut n = f64::from(st.stripes);
                            if slider(ui, "Stripes", "inspect:Stripes", &mut n, 2.0..=40.0, "") {
                                st.stripes = n.round() as u32;
                                // the stripes are worked out for the view: no new request
                            }
                            ui.horizontal(|ui| {
                                ui.label("Stripe direction");
                                combo(
                                    ui,
                                    "Stripe direction",
                                    "inspect:Stripe direction",
                                    STRIPE_AXES[st.stripe_axis.min(2)].0.to_owned(),
                                    |ui| {
                                        for (k, (name, _)) in STRIPE_AXES.iter().enumerate() {
                                            ui.selectable_value(&mut st.stripe_axis, k, *name);
                                        }
                                    },
                                );
                            });
                        }
                    }
                    Tool::Radius => {
                        let mut below = st.below;
                        if slider(
                            ui,
                            "List radii below",
                            "inspect:List radii below",
                            &mut below,
                            0.0..=50.0,
                            " mm",
                        ) {
                            st.below = below;
                            changed = true;
                        }
                    }
                    Tool::Thickness => {
                        let mut wall = st.min_wall;
                        if slider(
                            ui,
                            "Minimum wall",
                            "inspect:Minimum wall",
                            &mut wall,
                            0.0..=50.0,
                            " mm",
                        ) {
                            st.min_wall = wall;
                        }
                    }
                }
                if checkbox(
                    ui,
                    &mut self.inspect.show_map,
                    "Show colours",
                    "inspect:Show colours",
                ) {
                    // painting only
                }
                ui.separator();
                let st = &self.inspect;
                if busy {
                    ui.label(RichText::new("Working...").weak());
                }
                if let Some(e) = &st.error {
                    let warn = crate::theme::tokens_of(ui).warning;
                    let l = ui.label(RichText::new(e).color(warn));
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, e));
                }
                if let Some(r) = &st.result {
                    report(ui, tool, st, r);
                }
                if tool == Tool::Thickness {
                    ui.separator();
                    if button(
                        ui,
                        "Run",
                        "inspect:Run",
                        in_front && !busy,
                        Some("Wait for the check that is running."),
                    ) {
                        changed = true;
                    }
                }
            });
        if changed {
            self.inspect.pending = true;
        }
        if !open {
            self.inspect_close();
        }
    }
}

/// The command name as a static string (the in-flight marker holds one of the four).
fn name_static(name: &str) -> &'static str {
    Tool::ALL
        .into_iter()
        .map(Tool::command)
        .find(|c| *c == name)
        .unwrap_or("inspect.draft")
}

/// The line of the status for an answer.
pub fn summary(tool: Tool, r: &Value) -> String {
    match tool {
        Tool::Draft => format!(
            "lowest draft {:.1} deg, {} faces below {:.1} deg",
            num(&r["lowest_deg"]).unwrap_or(0.0),
            r["count_below"],
            num(&r["required_deg"]).unwrap_or(0.0)
        ),
        Tool::Curvature => format!("{} faces", r["count_faces"]),
        Tool::Radius => match num(&r["min_radius"]) {
            Some(x) => format!(
                "smallest radius {x:.2} mm ({}) at {}",
                r["min"]["kind"].as_str().unwrap_or(""),
                at_text(&r["min"]["at"])
            ),
            None => "no rounded place".to_owned(),
        },
        Tool::Thickness => match num(&r["min_thickness"]) {
            Some(x) => format!("thinnest {x:.2} mm at {}", at_text(&r["min"]["at"])),
            None => "no wall found".to_owned(),
        },
    }
}

fn report(ui: &mut egui::Ui, tool: Tool, st: &InspectUi, r: &Value) {
    match tool {
        Tool::Draft => {
            let (req, max) = (st.required, st.max);
            swatch(ui, RED, &format!("Below {req:.1} deg"));
            swatch(ui, GREEN, &format!("{req:.1} to {max:.1} deg"));
            swatch(ui, BLUE, &format!("Above {max:.1} deg"));
            let t = format!(
                "Lowest draft {:.1} deg, highest {:.1} deg",
                num(&r["lowest_deg"]).unwrap_or(0.0),
                num(&r["highest_deg"]).unwrap_or(0.0)
            );
            let l = ui.label(&t);
            l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
            let below = r["below_required"].as_array().cloned().unwrap_or_default();
            let t = format!("Faces below {req:.1} deg: {}", below.len());
            let l = ui.label(RichText::new(&t).strong());
            l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
            rows(ui, &below, |f| {
                format!(
                    "Face {} ({}): {:.1} deg",
                    f["face"],
                    f["type"].as_str().unwrap_or("?"),
                    num(&f["lowest_deg"]).unwrap_or(0.0)
                )
            });
        }
        Tool::Curvature => {
            let mode = st.mode_word();
            let g = &r["ranges"];
            match mode {
                "gaussian" | "mean" => {
                    let (lo, hi) = (
                        num(&g[mode]["min"]).unwrap_or(0.0),
                        num(&g[mode]["max"]).unwrap_or(0.0),
                    );
                    let m = lo.abs().max(hi.abs());
                    let unit = if mode == "gaussian" { "1/mm2" } else { "1/mm" };
                    legend_bar(
                        ui,
                        if mode == "gaussian" {
                            "Gaussian curvature"
                        } else {
                            "Mean curvature"
                        },
                        |t| diverging((t * 2.0 - 1.0) * m.max(1e-12), m.max(1e-12)),
                        &format!("{} (concave)", curv_text(-m)),
                        &format!("{} (convex) {unit}", curv_text(m)),
                    );
                    let t = format!("Range {} to {} {unit}", curv_text(lo), curv_text(hi));
                    let l = ui.label(&t);
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                }
                "radius" => {
                    let (lo, hi) = (
                        num(&g["radius"]["min"]).unwrap_or(0.0),
                        num(&g["radius"]["max"]).unwrap_or(0.0),
                    );
                    legend_bar(
                        ui,
                        "Radius",
                        |t| log_ramp(lo * (hi / lo.max(1e-9)).max(1.0).powf(t), lo, hi),
                        &format!("{lo:.2} mm"),
                        &format!("{hi:.2} mm"),
                    );
                    ui.label(RichText::new("Flat places have no radius (grey).").weak());
                }
                _ => {
                    let t = format!(
                        "{} stripes along {}: a smooth, even flow of the stripes means a smooth surface; a kink means a crease.",
                        st.stripes,
                        STRIPE_AXES[st.stripe_axis.min(2)].0
                    );
                    let l = ui.label(&t);
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                }
            }
        }
        Tool::Radius => {
            match num(&r["min_radius"]) {
                Some(x) => {
                    let t = format!(
                        "Smallest radius {x:.2} mm ({}) on face {} at {}",
                        r["min"]["kind"].as_str().unwrap_or(""),
                        r["min"]["face"],
                        at_text(&r["min"]["at"])
                    );
                    let l = ui.label(RichText::new(&t).strong());
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                    for (key, name) in [("min_convex", "convex"), ("min_concave", "concave")] {
                        let t = match num(&r[key]["radius"]) {
                            Some(v) => {
                                format!("Smallest {name}: {v:.2} mm (face {})", r[key]["face"])
                            }
                            None => format!("Smallest {name}: none"),
                        };
                        let l = ui.label(&t);
                        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                    }
                    let (lo, hi) = (x, 4.0 * x);
                    legend_bar(
                        ui,
                        "Radius",
                        |t| log_ramp(lo * (hi / lo).powf(t), lo, hi),
                        &format!("{lo:.2} mm"),
                        &format!("{hi:.2} mm and more"),
                    );
                }
                None => {
                    let t = "Every face is flat: there is no rounded place.";
                    let l = ui.label(t);
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, t));
                }
            }
            if st.below > 0.0 {
                let faces = r["faces_below"].as_array().cloned().unwrap_or_default();
                let t = format!(
                    "Faces with a radius below {:.1} mm: {}",
                    st.below,
                    faces.len()
                );
                let l = ui.label(RichText::new(&t).strong());
                l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                rows(ui, &faces, |f| {
                    format!(
                        "Face {} ({}): {:.2} mm, {}",
                        f["face"],
                        f["type"].as_str().unwrap_or("?"),
                        num(&f["radius"]).unwrap_or(0.0),
                        f["kind"].as_str().unwrap_or("")
                    )
                });
            }
        }
        Tool::Thickness => match num(&r["min_thickness"]) {
            Some(lo) => {
                let hi = num(&r["max_thickness"]).unwrap_or(lo);
                let t = format!(
                    "Thinnest {lo:.2} mm on face {} at {}",
                    r["min"]["face"],
                    at_text(&r["min"]["at"])
                );
                let l = ui.label(RichText::new(&t).strong());
                l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                let t = format!("Thickest {hi:.2} mm on face {}", r["max"]["face"]);
                let l = ui.label(&t);
                l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                if st.min_wall > 0.0 {
                    swatch(ui, RED, &format!("Thinner than {:.1} mm", st.min_wall));
                }
                legend_bar(
                    ui,
                    "Thickness",
                    |t| {
                        let a = if st.min_wall > 0.0 {
                            st.min_wall.clamp(lo, hi)
                        } else {
                            lo
                        };
                        linear_ramp(a + t * (hi - a), a, hi.max(a + 1e-9))
                    },
                    &format!("{lo:.2} mm"),
                    &format!("{hi:.2} mm"),
                );
                if st.min_wall > 0.0 {
                    let faces = r["thin"]["faces"].as_array().cloned().unwrap_or_default();
                    let t = format!(
                        "Faces thinner than {:.1} mm: {} (area {:.1} mm2)",
                        st.min_wall,
                        faces.len(),
                        num(&r["thin"]["area"]).unwrap_or(0.0)
                    );
                    let l = ui.label(RichText::new(&t).strong());
                    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &t));
                    rows(ui, &faces, |f| {
                        format!(
                            "Face {} ({}): {:.2} mm",
                            f["face"],
                            f["type"].as_str().unwrap_or("?"),
                            num(&f["min"]).unwrap_or(0.0)
                        )
                    });
                }
                ui.label(
                    RichText::new("A sampling check: measured along the surface normal.")
                        .weak()
                        .small(),
                );
            }
            None => {
                let t = r["note"].as_str().unwrap_or("No wall found.");
                let l = ui.label(t);
                l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, t));
            }
        },
    }
}

/// The stripes: 64 texels, light in the first half and dark in the second, repeating.
fn stripe_texture(ctx: &egui::Context) -> TextureHandle {
    let n = 64;
    let mut px = Vec::with_capacity(n * 2);
    for _ in 0..2 {
        for k in 0..n {
            px.push(if k < n / 2 {
                Color32::from_rgb(245, 245, 245)
            } else {
                Color32::from_rgb(25, 25, 30)
            });
        }
    }
    let image = egui::ColorImage {
        size: [n, 2],
        source_size: egui::vec2(n as f32, 2.0),
        pixels: px,
    };
    ctx.load_texture(
        "inspect-zebra",
        image,
        TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::Repeat,
            mipmap_mode: None,
        },
    )
}

//! The Measure tool: pick corners, edges and faces in the view and read what they come to in the
//! Measure window (lengths, radii, areas, angles, distances), each value with a button that
//! copies it.
//!
//! A click in the view while measuring takes, in this order: a corner within
//! [`crate::docs::Doc::SNAP_PX`] of the pointer, an edge within [`EDGE_PX`], or the face under the
//! pointer. Two picks make a measurement; a third click starts a new one. The exact values come
//! from the session (`measure.entities`, on the kernel's own geometry); the distance between two
//! corners is worked out here at once (also for a document the session does not hold).
//!
//! Every value is written in the document's units (`document.set_units`, chosen in the window):
//! a length unit (mm, cm, m, in, ft) and an angle unit (degrees, radians, gradians), always with
//! the unit in the text. The units chosen can also be kept as the start for new documents.
//!
//! With *Add up* on, every click adds a pick (up to [`MAX_PICKS`]) instead of starting again after
//! two: edges give their total length and whether they join into a loop, faces their total area,
//! corners the length of the path through them.

use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::json;
pub use sf_assembly::measure::{MAX_PICKS, Quantity, Row, Target};
use sf_core::units::{self, AngleUnit, LengthUnit, UnitSystem};
use sf_viewport::Element;

use crate::docs::Doc;
use crate::shell::Shell;

/// The tip keys of the window's own controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 7] = [
    "measure:Copy",
    "measure:Units",
    "measure:Clear",
    "measure:Angles",
    "measure:Sum",
    "measure:CopyAll",
    "measure:Default",
];

/// Where the units new documents start with are kept: `units.json` in the settings folder.
pub fn default_units_path() -> std::path::PathBuf {
    UNITS_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| sf_spacemouse::config::config_dir().join("units.json"))
}

/// Keep the units file somewhere else (for a test, so it cannot disturb a person's settings).
pub fn set_default_units_path(path: std::path::PathBuf) {
    *UNITS_FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
}

static UNITS_FILE: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// Read the units new documents start with (at start-up). True when a file was read.
pub fn load_default_units() -> bool {
    units::load_default(&default_units_path())
}

/// The window's title (and its accessibility name).
pub const TITLE: &str = "Measure";

/// The window's id.
pub const WINDOW_ID: &str = "measure-window";

/// How tall the window is taken to be before it has been shown (the units, a hint, a footer).
const HEIGHT_GUESS: f32 = 200.0;

/// How near the pointer must be to an edge (in screen pixels) for a click to take the edge
/// rather than the face beside it.
pub const EDGE_PX: f64 = 6.0;

/// The tokens of the questions sent to the session, so a late answer to an old pick is dropped.
static TOKENS: AtomicU64 = AtomicU64::new(1);

/// One pick: what was taken, on which body, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    /// The body's id in the view (its place in the session's list of bodies).
    pub body: u32,
    pub name: String,
    pub target: Target,
    /// The edge's or the face's number in the body.
    pub index: Option<u32>,
    /// Where it was picked (for a corner: the corner itself).
    pub point: [f64; 3],
}

impl Pick {
    /// What it is, for the window: "Corner of Body", "Edge 3 of Body".
    pub fn describe(&self) -> String {
        let what = match (self.target, self.index) {
            (Target::Vertex, _) => "Corner".to_owned(),
            (Target::Point, _) => "Point".to_owned(),
            // numbered as the Properties panel numbers them
            (Target::Edge, Some(k)) => format!("Edge {k}"),
            (Target::Face, Some(k)) => format!("Face {k}"),
            (Target::Edge, None) => "Edge".to_owned(),
            (Target::Face, None) => "Face".to_owned(),
            (Target::Body, _) => "Body".to_owned(),
        };
        format!("{what} of {}", self.name)
    }

    fn point_like(&self) -> bool {
        matches!(self.target, Target::Vertex | Target::Point)
    }
}

/// The measurement being made in a document.
#[derive(Debug, Clone, Default)]
pub struct Measured {
    /// None, one, two or (adding up) more.
    pub picks: Vec<Pick>,
    /// Adding up: every click adds a pick, the picks are summed (a loop of edges, a set of faces).
    pub sum: bool,
    /// What they come to.
    pub rows: Vec<Row>,
    /// The token of the question the session has not answered yet.
    pub waiting: Option<u64>,
    /// Why the session could not measure them.
    pub note: Option<String>,
}

impl Measured {
    /// Forgotten, except whether it adds up.
    pub fn cleared(&self) -> Measured {
        Measured {
            sum: self.sum,
            ..Measured::default()
        }
    }
}

/// A value as the person reads it: in `unit` with the unit, an angle in degrees.
pub fn value_text(row: &Row, unit: LengthUnit) -> String {
    value_in(row, UnitSystem::new(unit, AngleUnit::Degree))
}

/// A value as the person reads it in the document's units: a length, an area or an angle with
/// its unit.
pub fn value_in(row: &Row, system: UnitSystem) -> String {
    match row.quantity {
        Quantity::Length => system.length(row.value),
        Quantity::Area => system.area(row.value),
        Quantity::Angle => system.angle(row.value),
    }
}

/// Every value of a measurement, a line each (`label: value`), with what it belongs to: for the
/// clipboard.
pub fn copy_all_text(m: &Measured, system: UnitSystem) -> String {
    let mut out = String::new();
    let mut block = |caption: &str, of: Option<usize>| {
        let rows: Vec<&Row> = m.rows.iter().filter(|r| r.of == of).collect();
        if rows.is_empty() {
            return;
        }
        out.push_str(caption);
        out.push('\n');
        for r in rows {
            out.push_str(&format!("{}: {}\n", r.label, value_in(r, system)));
        }
    };
    for (k, p) in m.picks.iter().enumerate() {
        block(
            &format!("{}: {}", pick_caption(k, m.picks.len()), p.describe()),
            Some(k),
        );
    }
    block(
        if m.picks.len() > 2 {
            "Together"
        } else {
            "Between them"
        },
        None,
    );
    out
}

/// What the window calls the `k`th of `n` picks: First and Second for two, else Pick 3.
pub fn pick_caption(k: usize, n: usize) -> String {
    match (k, n) {
        (0, 1 | 2) => "First".to_owned(),
        (1, 2) => "Second".to_owned(),
        _ => format!("Pick {}", k + 1),
    }
}

/// The distance between two points and its steps, as `measure.entities` gives it.
pub fn point_rows(a: [f64; 3], b: [f64; 3]) -> Vec<Row> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let r = |key: &str, label: &str, value: f64| Row {
        key: key.to_owned(),
        label: label.to_owned(),
        quantity: Quantity::Length,
        value,
        of: None,
    };
    vec![
        r("distance", "Distance", len),
        r("dx", "dX", d[0]),
        r("dy", "dY", d[1]),
        r("dz", "dZ", d[2]),
    ]
}

/// What can be said of the picks without the kernel: where a corner is, and the distance between
/// two corners or points.
pub fn local_rows(picks: &[Pick]) -> Vec<Row> {
    let mut out = Vec::new();
    for (i, p) in picks.iter().enumerate().filter(|(_, p)| p.point_like()) {
        for (k, (key, label)) in [("x", "X"), ("y", "Y"), ("z", "Z")].iter().enumerate() {
            out.push(Row {
                key: (*key).to_owned(),
                label: (*label).to_owned(),
                quantity: Quantity::Length,
                value: p.point[k],
                of: Some(i),
            });
        }
    }
    if let [a, b] = picks
        && a.point_like()
        && b.point_like()
    {
        out.extend(point_rows(a.point, b.point));
    }
    // three or more corners: the length of the path through them in the order they were picked
    if picks.len() > 2 && picks.iter().all(Pick::point_like) {
        let path: f64 = picks
            .windows(2)
            .map(|w| {
                let d = [0, 1, 2].map(|k| w[1].point[k] - w[0].point[k]);
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            })
            .sum();
        out.push(Row {
            key: "path_length".to_owned(),
            label: "Path length".to_owned(),
            quantity: Quantity::Length,
            value: path,
            of: None,
        });
    }
    out
}

/// The one value that says most, for the label in the view and the status line: the distance
/// between the picks, else the first value of the last pick (a corner's place is not one).
pub fn headline(m: &Measured) -> Option<&Row> {
    let between = [
        "distance",
        "min_distance",
        "total_length",
        "total_area",
        "path_length",
    ];
    // the sum of many picks says more than the distance between the first two
    let first = if m.picks.len() > 2 {
        m.rows
            .iter()
            .find(|r| r.of.is_none() && between[2..].contains(&r.key.as_str()))
    } else {
        None
    };
    first
        .or_else(|| {
            m.rows
                .iter()
                .find(|r| r.of.is_none() && between[..2].contains(&r.key.as_str()))
        })
        .or_else(|| {
            let last = m.picks.len().checked_sub(1)?;
            m.rows
                .iter()
                .find(|r| r.of == Some(last) && !["x", "y", "z"].contains(&r.key.as_str()))
        })
        .or_else(|| m.rows.iter().find(|r| r.of.is_none()))
}

/// The text of the label in the view: the headline value with its name and unit.
pub fn headline_text(m: &Measured, unit: LengthUnit) -> Option<String> {
    headline_text_in(m, UnitSystem::new(unit, AngleUnit::Degree))
}

/// The same in the document's units.
pub fn headline_text_in(m: &Measured, system: UnitSystem) -> Option<String> {
    headline(m).map(|r| format!("{} {}", r.label, value_in(r, system)))
}

fn dist2(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

/// How far `p` is from the segment `a`-`b` (screen pixels), and where along it (0 to 1).
fn to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
    };
    let q = (a.0 + t * dx, a.1 + t * dy);
    (dist2(p, q).sqrt(), t)
}

/// What a measuring click at pixel `(px, py)` of a view `w` by `h` takes: a corner near the
/// pointer, else an edge near it, else the face under it (only on the side of the model facing
/// the eye, and never a hidden body). `None` off the model.
pub fn pick_at(doc: &Doc, px: f64, py: f64, w: f64, h: f64) -> Option<Pick> {
    let shown = || {
        doc.bodies
            .iter()
            .filter(move |b| !doc.hidden.contains(&b.id) && !crate::printbed::is_bed(b.id))
    };
    let (o, dir) = doc.camera.ray(px, py, w, h);
    let hit = sf_viewport::ray_hit(shown(), o, dir);
    // what is behind the hit is hidden by it
    let depth = hit
        .as_ref()
        .and_then(|h0| doc.camera.project(h0.point, w, h))
        .map(|(_, _, z)| z);
    let in_front = |z: f64| depth.is_none_or(|d| z <= d + 0.01 * d.abs() + 1e-6);
    let name = |id: u32| doc.body(id).map_or_else(String::new, |b| b.name.clone());
    // a corner
    let mut corner: Option<(f64, u32, [f64; 3])> = None;
    // an edge: (pixels, body, edge, point on it)
    let mut edge: Option<(f64, u32, u32, [f64; 3])> = None;
    for b in shown() {
        for (k, line) in b.edges.iter().enumerate() {
            let flat: Vec<Option<(f64, f64, f64)>> =
                line.iter().map(|p| doc.camera.project(*p, w, h)).collect();
            for end in [line.first(), line.last()].into_iter().flatten() {
                let Some((x, y, z)) = doc.camera.project(*end, w, h) else {
                    continue;
                };
                let d = dist2((x, y), (px, py)).sqrt();
                if in_front(z) && d <= Doc::SNAP_PX && corner.is_none_or(|(e, _, _)| d < e) {
                    corner = Some((d, b.id, *end));
                }
            }
            for (s, pair) in flat.windows(2).enumerate() {
                let [Some(a), Some(c)] = [pair[0], pair[1]] else {
                    continue;
                };
                let (d, t) = to_segment((px, py), (a.0, a.1), (c.0, c.1));
                let z = a.2 + t * (c.2 - a.2);
                if in_front(z) && d <= EDGE_PX && edge.is_none_or(|(e, ..)| d < e) {
                    let (p0, p1) = (line[s], line[s + 1]);
                    let at = [0, 1, 2].map(|i| p0[i] + t * (p1[i] - p0[i]));
                    edge = Some((d, b.id, k as u32, at));
                }
            }
        }
    }
    if let Some((_, body, point)) = corner {
        return Some(Pick {
            body,
            name: name(body),
            target: Target::Vertex,
            index: None,
            point,
        });
    }
    if let Some((_, body, k, point)) = edge {
        return Some(Pick {
            body,
            name: name(body),
            target: Target::Edge,
            index: Some(k),
            point,
        });
    }
    let hit = hit?;
    // (a reference mesh has no faces to measure: the place on it is taken)
    let face = doc
        .body(hit.body)
        .filter(|b| !sf_bridge::meshes::is_mesh(b.id))
        .and_then(|b| b.ray_face(o, dir))
        .map(|(k, _)| k);
    Some(Pick {
        body: hit.body,
        name: name(hit.body),
        target: if face.is_some() {
            Target::Face
        } else {
            Target::Point
        },
        index: face,
        point: hit.point,
    })
}

fn why_default(session: bool) -> Option<&'static str> {
    (!session).then_some("Only a document in the session keeps a unit.")
}

/// What the status line says of a measurement.
fn status_of(m: &Measured, system: UnitSystem) -> String {
    let unit = system.length;
    let by = |key: &str| m.rows.iter().find(|r| r.key == key && r.of.is_none());
    if let (Some(d), Some(x), Some(y), Some(z)) = (by("distance"), by("dx"), by("dy"), by("dz")) {
        return format!(
            "Distance {}  (x {}, y {}, z {})",
            value_in(d, system),
            units::length_number(x.value, unit),
            units::length_number(y.value, unit),
            units::length_number(z.value, unit),
        );
    }
    if let Some(n) = &m.note {
        return format!("Measure: {n}");
    }
    match (m.picks.len(), headline_text_in(m, system)) {
        (_, None) if m.waiting.is_some() => "Measure: measuring...".into(),
        (1, Some(t)) if !m.sum => format!("{t}. Click a second thing to measure between them"),
        (1, Some(t)) => format!("{t}. Click more to add them up"),
        (1, None) => "Measure: click the second thing".into(),
        (_, Some(t)) => t,
        _ => "Measure: click a corner, an edge or a face".into(),
    }
}

impl Shell {
    /// A click in the view while measuring, at pixel `(px, py)` of the view `w` by `h` of
    /// document `i`.
    pub fn measure_click(&mut self, i: usize, px: f64, py: f64, w: f64, h: f64) {
        let Some(doc) = self.docs.get_mut(i) else {
            return;
        };
        if doc.measured.picks.len() >= if doc.measured.sum { MAX_PICKS } else { 2 } {
            doc.measured = doc.measured.cleared();
            doc.measure.clear();
        }
        let Some(pick) = pick_at(doc, px, py, w, h) else {
            self.status = "Measure: that is not on the model".into();
            return;
        };
        doc.measure.push(pick.point);
        doc.measured.picks.push(pick);
        doc.measured.note = None;
        doc.measured.rows = local_rows(&doc.measured.picks);
        // the picked edges and faces are shown picked
        let shown: Vec<crate::docs::Sel> = doc
            .measured
            .picks
            .iter()
            .filter_map(|p| match (p.target, p.index) {
                (Target::Edge, Some(k)) => Some((p.body, Some(Element::Edge(k)))),
                (Target::Face, Some(k)) => Some((p.body, Some(Element::Face(k)))),
                _ => None,
            })
            .collect();
        doc.select_all(shown);
        // the exact values come from the session; two corners need nothing more
        let corners_only = doc.measured.picks.iter().all(Pick::point_like);
        let two_bodies = matches!(&doc.measured.picks[..], [a, b] if a.body != b.body);
        let ask = doc.session && (!corners_only || two_bodies);
        doc.measured.waiting = None;
        if ask && let (Some(id), Some(live)) = (doc.id.clone(), self.live.as_ref()) {
            let token = TOKENS.fetch_add(1, Ordering::Relaxed);
            let picks: Vec<serde_json::Value> = doc
                .measured
                .picks
                .iter()
                .map(|p| {
                    json!({"body": p.body, "name": p.name, "target": p.target,
                        "index": p.index, "point": p.point})
                })
                .collect();
            live.command(
                "measure.entities",
                json!({"doc": id, "picks": picks, "token": token}),
            );
            doc.measured.waiting = Some(token);
        } else if !corners_only && !doc.session {
            doc.measured.note =
                Some("edges and faces are measured once the document is in the session".into());
        }
        self.status = status_of(&doc.measured, doc.system());
    }

    /// An answer of the session for the Measure tool. True when it was one.
    pub fn measure_answered(&mut self, name: &str, result: &serde_json::Value) -> bool {
        let ok = result["ok"] == json!(true);
        if name == "document.set_units" {
            let r = &result["result"];
            if ok
                && let Some(d) = self
                    .docs
                    .iter_mut()
                    .find(|d| d.id.as_deref() == r["doc"].as_str())
            {
                let system = UnitSystem::of(r["units"].as_str().unwrap_or("mm"));
                (d.units, d.angle) = (system.length, system.angle);
                self.status = format!(
                    "Lengths are shown in {}, angles in {}",
                    d.units.name().to_lowercase(),
                    d.angle.name().to_lowercase()
                );
            } else if !ok {
                self.status = format!(
                    "Could not change the unit: {}",
                    result["error"]["message"].as_str().unwrap_or("failed")
                );
            }
            return true;
        }
        if name != "measure.entities" {
            return false;
        }
        let r = &result["result"];
        let token = if ok {
            r["token"].as_u64()
        } else {
            // a refusal does not carry the token: it answers the newest question
            self.docs.iter().find_map(|d| d.measured.waiting)
        };
        let Some(d) = self
            .docs
            .iter_mut()
            .find(|d| token.is_some() && d.measured.waiting == token)
        else {
            // an answer to a pick that was replaced already
            return true;
        };
        d.measured.waiting = None;
        if ok {
            d.measured.rows = serde_json::from_value(r["rows"].clone()).unwrap_or_default();
            d.measured.note = None;
        } else {
            d.measured.note = Some(
                result["error"]["message"]
                    .as_str()
                    .unwrap_or("the session could not measure that")
                    .to_owned(),
            );
        }
        if self.measuring {
            self.status = status_of(&d.measured, d.system());
        }
        true
    }

    /// Whether the document in front has a model in a 3D view to measure: not the start screen,
    /// a drawing or a cutting sheet.
    pub fn measure_has_model(&self) -> bool {
        !self.home && !self.drawing_in_front() && !self.cam_in_front()
    }

    /// The tool goes off: the picks of every document go, and the status line's words of the
    /// tool with them.
    pub fn stop_measuring(&mut self) {
        self.measuring = false;
        for d in &mut self.docs {
            d.measure.clear();
            d.measured = Default::default();
        }
        if self.status.starts_with("Measure") {
            self.status = "Measure: off".into();
        }
    }

    /// The Measure window: shown while the tool is on, at the right of the view.
    pub fn measure_ui(&mut self, ctx: &egui::Context) {
        let id = egui::Id::new(WINDOW_ID);
        let was_open = id.with("was-open");
        // (run 6: it stayed open over a drawing, asking for a corner of a model it has not got)
        if self.measuring && !self.measure_has_model() {
            self.stop_measuring();
        }
        if !self.measuring {
            ctx.data_mut(|d| d.insert_temp(was_open, false));
            return;
        }
        let opening = !ctx.data(|d| d.get_temp::<bool>(was_open).unwrap_or(false));
        ctx.data_mut(|d| d.insert_temp(was_open, true));
        let i = self.active;
        let Some(doc) = self.docs.get(i) else {
            return;
        };
        let unit = doc.units;
        let system = doc.system();
        let m = doc.measured.clone();
        let doc_id = doc.id.clone();
        let session = doc.session && self.live.is_some();
        // at the right of the view under the cube, as the other tool windows (run 6: it opened
        // over the navigation cube); its rows scroll in the room left under that
        let keep = self.view_window_keep();
        let height = ctx
            .memory(|mem| mem.area_rect(id))
            .map_or(HEIGHT_GUESS, |r| r.height())
            .min(keep.height());
        let (win, down) =
            self.at_view_right_scrolling(ctx, egui::Window::new(TITLE), id, height, opening);
        let top = self.side_room().0.top() + down;
        let win = win.resizable(false).default_width(300.0);
        let head = crate::dialogshell::Head::new(TITLE)
            .purpose(crate::dialogshell::purpose_of("Measure"))
            .closable();
        let mut new_unit: Option<LengthUnit> = None;
        let mut new_angle: Option<AngleUnit> = None;
        let mut new_sum: Option<bool> = None;
        let mut make_default = false;
        let mut copy_all = false;
        let mut copied: Option<String> = None;
        let mut clear = false;
        let shown = crate::dialogshell::show(ctx, id, win, &head, |ui| {
            ui.set_width(300.0);
            let t = crate::theme::tokens_of(ui);
            let below = crate::dialogshell::footer_height(ui)
                + ui.spacing().window_margin.sum().y
                + 2.0 * crate::theme::stroke::HAIRLINE;
            let room = (keep.bottom()
                - top
                - crate::dialogshell::title_height(ui, head.purpose.is_some())
                - below)
                .max(3.0 * ui.spacing().interact_size.y);
            egui::ScrollArea::vertical()
                .id_salt("measure-window-scroll")
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    crate::dialogshell::form(ui, "measure-units", |ui| {
                        ui.label("Units");
                        let r = ui.add_enabled_ui(session, |ui| {
                            egui::ComboBox::from_id_salt("measure-units-combo")
                                .selected_text(unit.name())
                                .show_ui(ui, |ui| {
                                    for u in LengthUnit::ALL {
                                        if ui.selectable_label(u == unit, u.name()).clicked()
                                            && u != unit
                                        {
                                            new_unit = Some(u);
                                        }
                                    }
                                })
                                .response
                        });
                        let resp = r.inner;
                        resp.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::ComboBox, session, "Units")
                        });
                        let why =
                            (!session).then_some("Only a document in the session keeps a unit.");
                        let _ = crate::tips::on(resp, TIP_KEYS[1], "Units", why);
                        ui.end_row();
                        ui.label("Angles");
                        let r = ui.add_enabled_ui(session, |ui| {
                            egui::ComboBox::from_id_salt("measure-angles-combo")
                                .selected_text(system.angle.name())
                                .show_ui(ui, |ui| {
                                    for a in AngleUnit::ALL {
                                        if ui
                                            .selectable_label(a == system.angle, a.name())
                                            .clicked()
                                            && a != system.angle
                                        {
                                            new_angle = Some(a);
                                        }
                                    }
                                })
                                .response
                        });
                        let resp = r.inner;
                        resp.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::ComboBox, session, "Angles")
                        });
                        let _ = crate::tips::on(resp, TIP_KEYS[3], "Angles", why);
                        ui.end_row();
                    });
                    let mut sum = m.sum;
                    let c = crate::theme::paint::checkbox(ui, &mut sum, "Add up");
                    if crate::tips::on(c, TIP_KEYS[4], "Add up", None).changed() {
                        new_sum = Some(sum);
                    }
                    let d = crate::dialogshell::secondary_button(ui, "Use as default", session);
                    if crate::tips::on(d, TIP_KEYS[6], "Use as default", why_default(session))
                        .clicked()
                    {
                        make_default = true;
                    }
                    if m.picks.is_empty() {
                        ui.label(
                            RichText::new("Click a corner, an edge or a face of the model.")
                                .color(t.text_muted),
                        );
                    }
                    let mut rows_of = |ui: &mut egui::Ui, of: Option<usize>, caption: &str| {
                        let rows: Vec<&Row> = m.rows.iter().filter(|r| r.of == of).collect();
                        crate::dialogshell::section(ui, caption);
                        if rows.is_empty() {
                            let say = if m.waiting.is_some() {
                                "Measuring..."
                            } else {
                                "Nothing to show."
                            };
                            ui.label(RichText::new(say).color(t.text_muted));
                            return;
                        }
                        egui::Grid::new(("measure-rows", of))
                            .num_columns(3)
                            .spacing(egui::vec2(crate::theme::space::LG, crate::theme::space::XS))
                            .show(ui, |ui| {
                                for r in rows {
                                    let text = value_in(r, system);
                                    ui.label(RichText::new(&r.label).color(t.text_muted));
                                    ui.label(RichText::new(&text).color(t.text_strong).monospace());
                                    let b = crate::dialogshell::secondary_button(ui, "Copy", true);
                                    let name = format!("Copy {}", r.label);
                                    b.widget_info(|| {
                                        WidgetInfo::labeled(WidgetType::Button, true, &name)
                                    });
                                    if crate::tips::on(b, TIP_KEYS[0], &name, None).clicked() {
                                        copied = Some(format!("{}: {text}", r.label));
                                        ui.ctx().copy_text(text.clone());
                                    }
                                    ui.end_row();
                                }
                            });
                    };
                    for (k, p) in m.picks.iter().enumerate() {
                        let caption =
                            format!("{}: {}", pick_caption(k, m.picks.len()), p.describe());
                        rows_of(ui, Some(k), &caption);
                    }
                    if m.picks.len() == 2 {
                        rows_of(ui, None, "Between them");
                    } else if m.picks.len() > 2 {
                        rows_of(ui, None, "Together");
                    }
                    if let Some(n) = &m.note {
                        ui.label(RichText::new(n).color(t.warning));
                    }
                });
            crate::dialogshell::footer(ui, Some("Esc stops measuring"), |ui| {
                let c = crate::dialogshell::secondary_button(ui, "Clear", !m.picks.is_empty());
                if crate::tips::on(c, TIP_KEYS[2], "Clear", None).clicked() {
                    clear = true;
                }
                let a = crate::dialogshell::secondary_button(ui, "Copy all", !m.rows.is_empty());
                if crate::tips::on(a, TIP_KEYS[5], "Copy all", None).clicked() {
                    copy_all = true;
                }
            });
        });
        if (new_unit.is_some() || new_angle.is_some() || make_default)
            && let (Some(id), Some(live)) = (doc_id, self.live.as_ref())
        {
            let mut args = json!({"doc": id});
            args["units"] = json!(new_unit.unwrap_or(system.length).key());
            args["angle"] = json!(new_angle.unwrap_or(system.angle).key());
            args["make_default"] = json!(make_default);
            live.command("document.set_units", args);
            if make_default {
                // new documents start with these units, also the next time the program starts
                let chosen = UnitSystem::new(
                    new_unit.unwrap_or(system.length),
                    new_angle.unwrap_or(system.angle),
                );
                units::set_default_system(chosen);
                units::save_default(&default_units_path());
                self.status = format!("New documents start in {}", chosen.key());
            }
        }
        if let Some(on) = new_sum
            && let Some(d) = self.docs.get_mut(i)
        {
            d.measured = Measured {
                sum: on,
                ..Measured::default()
            };
            d.measure.clear();
            d.select(None);
            self.status = if on {
                "Measure: click edges or faces to add them up".into()
            } else {
                "Measure: click a corner, an edge or a face".into()
            };
        }
        if copy_all && let Some(d) = self.docs.get(i) {
            ctx.copy_text(copy_all_text(&d.measured, d.system()));
            self.status = "Copied all values".into();
        }
        if let Some(c) = copied {
            self.status = format!("Copied {c}");
        }
        if clear && let Some(d) = self.docs.get_mut(i) {
            d.measured = d.measured.cleared();
            d.measure.clear();
            d.select(None);
            self.status = "Measure: click a corner, an edge or a face".into();
        }
        if shown.closed {
            self.run_command("Measure");
        }
    }
}

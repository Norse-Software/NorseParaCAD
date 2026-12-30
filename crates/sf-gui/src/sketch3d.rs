//! Finished sketches in the 3D view. A sketch that no later feature has used (or that the eye in the
//! Model tree has turned on) is drawn as dashed lines in its own plane, over the picture of the
//! part, so the person sees where it lies and can click it to extrude it. The lines are painted by
//! egui over the viewport (like the stress colours), so the GPU picture is not touched; they are
//! drawn over the bodies and not hidden behind them.
//!
//! A sketch picked (in the Model tree or here) is drawn too, in the colour of the selection, even
//! when a feature has used it: that is how a sketch is shared, the next Extrude, Revolve or other
//! feature starting with the sketch that is picked (several features can be built from one).
//!
//! What is drawn comes from the sketch's description in the scene (`FeatureRow::outline`, the same
//! as `sketch.info`), and the 3D points of it are kept per scene, so a frame costs only the
//! projection of the points.

use std::collections::HashMap;

use eframe::egui::{self, Pos2, Rect, Stroke, Ui, pos2};
use sf_bridge::FeatureRow;
use sf_viewport::OrbitCamera;

use crate::sketchedit::SketchView;

/// Length of a dash and of the gap after it, in screen pixels.
pub const DASH_ON: f32 = 7.0;
pub const DASH_OFF: f32 = 4.0;
/// How near (pixels) a click has to be to a drawn sketch to pick it.
pub const HIT_PX: f32 = 6.0;
/// How many short lines a full turn of a circle is cut into.
const PER_TURN: usize = 72;

/// The keys of the tips this has (the eye of a sketch in the Model tree).
pub const TIP_KEYS: [&str; 3] = ["tree:Sketch eye", "tree:Origin eye", "tree:Sculpt eye"];

/// One dash that was painted, in screen pixels (for tests and for picking).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dash {
    pub sketch: i64,
    pub a: Pos2,
    pub b: Pos2,
}

#[derive(Debug, Default, Clone)]
pub struct Sketch3d {
    /// What the eye of a sketch was turned to; a sketch with no entry is shown when it is unused.
    toggles: HashMap<i64, bool>,
    /// The 3D points of each sketch's curves, valid for the scene `cache_gen`.
    cache: HashMap<i64, Vec<Vec<[f64; 3]>>>,
    cache_gen: Option<u64>,
    /// The dashes of the last frame.
    pub painted: Vec<Dash>,
    /// The curves of the last frame on the screen (the whole line, not the dashes).
    lines: Vec<(i64, Vec<Pos2>)>,
    /// What the eye of a work plane, axis, point or coordinate system was turned to (shown when
    /// there is no entry).
    pub(crate) work_toggles: HashMap<i64, bool>,
    /// The work feature a dialog is making now, drawn as a preview.
    /// The origin planes were drawn over the view, the part having no body (for tests).
    pub origin_shown: bool,
    /// What the eyes of the Model tree turned the three origin planes (XY, XZ, YZ) to; a plane
    /// with no entry is shown while the part has no body and hidden once it has one.
    pub origin_toggles: [Option<bool>; 3],
    pub work_preview: Option<FeatureRow>,
    /// The work geometry painted in the last frame.
    pub work_painted: Vec<crate::workview::Painted>,
    /// The cosmetic threads painted in the last frame.
    pub thread_painted: Vec<crate::threadview::Painted>,
}

impl Sketch3d {
    /// Whether the sketch is drawn: what the eye says, else when no later feature uses it.
    pub fn visible(&self, f: &FeatureRow) -> bool {
        self.toggles.get(&f.id).copied().unwrap_or(!f.consumed)
    }

    /// Whether the sketch is drawn now: visible, or picked (a used sketch picked to be shared by
    /// another feature is shown so the person sees what the next feature is built from).
    pub fn drawn(&self, f: &FeatureRow, picked: Option<i64>) -> bool {
        is_sketch(&f.kind) && !f.suppressed && (self.visible(f) || picked == Some(f.id))
    }

    /// The eye of the tree.
    pub fn toggle(&mut self, f: &FeatureRow) {
        let now = self.visible(f);
        self.toggles.insert(f.id, !now);
    }

    /// The sketch under a place on the screen, if a drawn curve passes within `HIT_PX` of it.
    pub fn hit(&self, at: Pos2) -> Option<i64> {
        let mut best: Option<(f32, i64)> = None;
        for (id, line) in &self.lines {
            for w in line.windows(2) {
                let d = distance_to_segment(at, w[0], w[1]);
                if d <= HIT_PX && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, *id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// The work plane whose drawn edge passes within `HIT_PX` of a place on the screen.
    pub fn hit_work_plane(&self, at: Pos2) -> Option<i64> {
        let mut best: Option<(f32, i64)> = None;
        for p in self.work_painted.iter().filter(|p| p.kind == "plane") {
            for w in p.at.windows(2) {
                let d = distance_to_segment(at, w[0], w[1]);
                if d <= HIT_PX && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, p.feature));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    fn for_scene(&mut self, scene: u64) {
        if self.cache_gen != Some(scene) {
            self.cache.clear();
            self.cache_gen = Some(scene);
        }
    }

    /// The curves of a sketch in space, made once and kept until the next scene.
    fn curves(&mut self, f: &FeatureRow) -> Option<&Vec<Vec<[f64; 3]>>> {
        let info = f.outline.as_ref()?;
        Some(self.cache.entry(f.id).or_insert_with(|| {
            if info["space"] == serde_json::json!(true) {
                // a 3D sketch: its curves are already in space
                return space_curves(info);
            }
            SketchView::from_info(info)
                .map(|v| curves_3d(&v))
                .unwrap_or_default()
        }))
    }

    /// The box round the sketches that are drawn: what a part with no body is fitted to.
    pub fn extent(&mut self, features: &[FeatureRow], scene: u64) -> Option<([f64; 3], [f64; 3])> {
        self.for_scene(scene);
        let mut found: Option<([f64; 3], [f64; 3])> = None;
        for f in features {
            if !is_sketch(&f.kind) || f.suppressed || !self.visible(f) {
                continue;
            }
            for p in self.curves(f).into_iter().flatten().flatten().copied() {
                let (lo, hi) = found.get_or_insert((p, p));
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        found
    }

    /// Paint the visible sketches over `view`, for the camera of the picture. `scene` counts the
    /// scenes from the session: the points are made again when it changes.
    pub fn paint(
        &mut self,
        ui: &Ui,
        view: Rect,
        cam: &OrbitCamera,
        features: &[FeatureRow],
        scene: u64,
        picked: Option<i64>,
    ) {
        self.painted.clear();
        self.lines.clear();
        self.for_scene(scene);
        let painter = ui.painter_at(view);
        let t = crate::theme::tokens_of(ui);
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        for f in features {
            if !self.drawn(f, picked) {
                continue;
            }
            if self.curves(f).is_none() {
                continue;
            }
            let curves = &self.cache[&f.id];
            let colour = if picked == Some(f.id) {
                t.view_selected
            } else {
                t.view_hover
            };
            let stroke = Stroke::new(1.6, colour);
            for curve in curves {
                for run in screen_runs(curve, cam, view, w, h) {
                    for [a, b] in dashes(&run, DASH_ON, DASH_OFF) {
                        self.painted.push(Dash { sketch: f.id, a, b });
                        painter.line_segment([a, b], stroke);
                    }
                    self.lines.push((f.id, run));
                }
            }
        }
    }
}

/// A 2D sketch or a 3D sketch.
pub fn is_sketch(kind: &str) -> bool {
    matches!(kind, "sketch" | "space_sketch")
}

/// The curves of a 3D sketch as `sketch.space_info` gives them (points along each).
pub fn space_curves(info: &serde_json::Value) -> Vec<Vec<[f64; 3]>> {
    info["entities"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|e| e["construction"] != serde_json::json!(true))
                .map(|e| {
                    e["samples"]
                        .as_array()
                        .map(|s| {
                            s.iter()
                                .filter_map(|p| {
                                    Some([p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?])
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                })
                .filter(|c| c.len() >= 2)
                .collect()
        })
        .unwrap_or_default()
}

/// The curves of a sketch (construction lines left out) as points in space.
pub fn curves_3d(v: &SketchView) -> Vec<Vec<[f64; 3]>> {
    v.entities
        .iter()
        .filter(|e| !e.construction)
        .flat_map(|e| {
            // a text is drawn by its letters, not by the baseline it stands on
            if e.text.is_some() {
                v.outlines(e, PER_TURN).split_off(1)
            } else {
                v.outlines(e, PER_TURN)
            }
        })
        .filter(|pts| pts.len() >= 2)
        .map(|pts| pts.iter().map(|p| to_world(v, *p)).collect())
        .collect()
}

/// A point of the sketch in space: along the plane's x direction, and along the one at a right
/// angle to it in the plane (normal x xdir).
pub fn to_world(v: &SketchView, p: [f64; 2]) -> [f64; 3] {
    let (o, n, x) = (v.origin, v.normal, v.xdir);
    let y = [
        n[1] * x[2] - n[2] * x[1],
        n[2] * x[0] - n[0] * x[2],
        n[0] * x[1] - n[1] * x[0],
    ];
    [0, 1, 2].map(|i| o[i] + x[i] * p[0] + y[i] * p[1])
}

/// The curve on the screen, cut where it goes behind the eye.
fn screen_runs(
    curve: &[[f64; 3]],
    cam: &OrbitCamera,
    view: Rect,
    w: f64,
    h: f64,
) -> Vec<Vec<Pos2>> {
    let mut runs: Vec<Vec<Pos2>> = vec![];
    let mut now: Vec<Pos2> = vec![];
    for p in curve {
        match cam.project(*p, w, h) {
            Some((x, y, _)) => now.push(pos2(view.min.x + x as f32, view.min.y + y as f32)),
            None => {
                if now.len() >= 2 {
                    runs.push(std::mem::take(&mut now));
                }
                now.clear();
            }
        }
    }
    if now.len() >= 2 {
        runs.push(now);
    }
    runs
}

/// A line of points cut into dashes of `on` pixels with `off` pixels between them, running on
/// round the corners.
pub fn dashes(line: &[Pos2], on: f32, off: f32) -> Vec<[Pos2; 2]> {
    let mut out = vec![];
    let Some(&first) = line.first() else {
        return out;
    };
    let (mut drawing, mut left, mut start) = (true, on, first);
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b - a).length();
        if len <= f32::EPSILON {
            continue;
        }
        let dir = (b - a) / len;
        let mut at = 0.0;
        while at < len - 1e-4 {
            let step = left.min(len - at);
            at += step;
            left -= step;
            if left <= 1e-4 {
                let here = a + dir * at;
                if drawing {
                    out.push([start, here]);
                } else {
                    start = here;
                }
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
        }
        // a dash is cut at a corner and goes on round it
        if drawing {
            if (b - start).length() > 0.5 {
                out.push([start, b]);
            }
            start = b;
        }
    }
    out
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    };
    (p - (a + ab * t)).length()
}

/// The eye in front of a sketch in the Model tree: on when the sketch is drawn in the view.
pub fn eye(ui: &mut Ui, sketch: &str, on: bool) -> egui::Response {
    let (resp, name) = eye_parts(ui, "sketch", sketch, on);
    crate::tips::on(resp, TIP_KEYS[0], &name, None)
}

/// The same eye for any kind of thing drawn in the view (`what` is its word in the name).
pub fn eye_for(ui: &mut Ui, what: &str, sketch: &str, on: bool) -> egui::Response {
    let (resp, name) = eye_parts(ui, what, sketch, on);
    resp.on_hover_text(name)
}

pub(crate) fn eye_parts(
    ui: &mut Ui,
    what: &str,
    sketch: &str,
    on: bool,
) -> (egui::Response, String) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(18.0, 16.0), egui::Sense::click());
    let name = format!("{} {what} {sketch}", if on { "Hide" } else { "Show" });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    let ink = if on {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let c = rect.center();
    let p = ui.painter();
    p.add(egui::Shape::ellipse_stroke(
        c,
        egui::vec2(7.0, 4.0),
        Stroke::new(1.2, ink),
    ));
    if on {
        p.circle_filled(c, 2.2, ink);
    } else {
        p.line_segment(
            [c - egui::vec2(6.0, -4.0), c + egui::vec2(6.0, -4.0)],
            Stroke::new(1.4, ink),
        );
    }
    (resp, name)
}

/// What the status line says when a sketch that a feature has used already is picked: it can be
/// used again.
pub fn shared_words(name: &str) -> String {
    format!(
        "Selected sketch {name}, already used by a feature: Extrude, Revolve and the other features can use it again (one sketch, shared)"
    )
}

impl crate::shell::Shell {
    /// Draw the finished sketches of the part in front over its 3D view.
    pub fn sketch3d_overlay(&mut self, ui: &Ui, view: Rect, i: usize) {
        // the Print tab shows the part where it stands on the plate: sketches and work geometry
        // are at the part's own coordinates and would float outside the bed
        let on_print = self.on_print_tab();
        let Some(doc) = self.docs.get_mut(i) else {
            return;
        };
        if on_print || (doc.features.is_empty() && doc.sketch3d.work_preview.is_none()) {
            doc.sketch3d.painted.clear();
            doc.sketch3d.lines.clear();
            doc.sketch3d.work_painted.clear();
            doc.sketch3d.thread_painted.clear();
            return;
        }
        let cam = doc.camera;
        let (scene, picked) = (doc.scene_gen, doc.selected_feature);
        let size = doc
            .bounds
            .map_or(100.0, |(lo, hi)| {
                (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max)
            })
            .max(20.0)
            / 3.0;
        let mut s = std::mem::take(&mut doc.sketch3d);
        s.paint(ui, view, &cam, &doc.features, scene, picked);
        s.paint_work(ui, view, &cam, &doc.features, size);
        s.paint_threads(ui, view, &cam, &doc.features);
        doc.sketch3d = s;
    }

    /// A work plane was picked (in the Model tree or in the 3D view): the face that was selected
    /// lets go, so Start 2D Sketch draws on the plane, and the status line says so.
    pub fn work_plane_picked(&mut self, i: usize, id: i64) {
        let Some(doc) = self.docs.get_mut(i) else {
            return;
        };
        let Some(f) = doc
            .features
            .iter()
            .find(|f| f.id == id && f.kind == "workplane")
        else {
            return;
        };
        let name = f.name.clone();
        doc.select(None);
        self.status = format!("Selected {name}: Start 2D Sketch draws on it");
    }

    /// A click in the 3D view on a dashed sketch picks that sketch (the Extrude window then
    /// starts with it); one on the edge of a work plane picks the plane. False when the click
    /// was not on one.
    pub fn pick_sketch3d(&mut self, i: usize, at: Option<Pos2>) -> bool {
        let Some(id) = at.and_then(|p| self.docs.get(i)?.sketch3d.hit(p)) else {
            let plane = at.and_then(|p| self.docs.get(i)?.sketch3d.hit_work_plane(p));
            let Some(id) = plane else {
                return false;
            };
            self.docs[i].selected_feature = Some(id);
            self.work_plane_picked(i, id);
            return true;
        };
        let doc = &mut self.docs[i];
        doc.select(None);
        doc.selected_feature = Some(id);
        let f = doc.features.iter().find(|f| f.id == id);
        let name = f.map_or("?", |f| f.name.as_str()).to_owned();
        self.status = if f.is_some_and(|f| f.consumed) {
            shared_words(&name)
        } else {
            format!("Selected sketch {name}")
        };
        true
    }
}

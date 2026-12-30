//! The layer preview of the Print tab (feedback: "we need a preview of the layers: where the layers
//! fall; slide up and down through the layers with a ghost of the model, as in the slicer after
//! slicing"). It is not a toolpath preview: Norse ParaCAD does not slice. It shows where layers of a
//! chosen height fall on the plated print.
//!
//! * The switch "Layer preview", the layer height and the first layer height are in the sidebar
//!   section "Layers" ([`Shell::print_layers_panel`]). Apply keeps the two heights in the
//!   document's print recipe (`print.layers_set`); nothing else is sent.
//! * A vertical slider at the right edge of the 3D view picks the layer (the top handle is the
//!   current layer, the label says `Layer N  Z mm`). The up and down arrow keys and the mouse
//!   wheel over the slider step one layer, Home and End jump to the first and the last.
//! * The picture ([`layered`]): everything under the layer's top is solid, the cut face of every
//!   piece (body, region, support, brim, raft) is drawn light in the piece's own colour at the top
//!   of the layer, and everything above is a translucent ghost.
//!
//! The layer table (how many layers, where each ends) is the engine's (`print.layers`); the cut
//! face is the section code of Show cuts ([`crate::printview::cap_faces`]), sampled at the middle
//! of the layer as a slicer does.

use eframe::egui::{self, Pos2, Rect, RichText, Sense, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_kernel::mesh::FaceMesh;
use sf_viewport::{Body, Surface};

use crate::docs::Doc;
use crate::shell::Shell;

/// The ghost of the model above the layer.
pub const GHOST_OPACITY: f32 = 0.18;
/// The numbers of the bodies the layer view adds (ghosts, cut faces).
pub const GHOST_FROM: u32 = 0x7D00_0000;
pub const CAP_FROM: u32 = 0x7E00_0000;
/// How near the plane (mm) a piece of a face counts as lying on it (rounding in the layer table).
const ON_PLANE: f64 = 1e-6;

/// The slider's distance from the right edge of the 3D view, and from its top and bottom.
pub const SLIDER_RIGHT: f32 = 34.0;
///
/// The top is under the view cube and its three round buttons (they reach 222 points down from the
/// top of the view, `dialogplace::UNDER_CUBE` is the room for them) and under the number of the
/// last layer, which stands above the track; the track would run through the menu button else.
pub const SLIDER_TOP: f32 = 256.0;
pub const SLIDER_BOTTOM: f32 = 64.0;
/// The half width of the place that takes the pointer.
const GRIP: f32 = 16.0;

/// Where the picture is cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerView {
    /// The layer's bottom and top, and the height it is sampled at (the middle).
    pub bottom: f64,
    pub top: f64,
    pub mid: f64,
    /// The model above the layer as a ghost.
    pub ghost: bool,
}

/// What the layer preview of one document holds.
#[derive(Debug, Clone, Default)]
pub struct LayersState {
    pub on: bool,
    /// The model above the layer is not drawn as a ghost.
    pub ghost_off: bool,
    /// The layer in front, counted from 1.
    pub layer: usize,
    /// The top of each layer (the engine's table).
    pub tops: Vec<f64>,
    /// The height of the print.
    pub height: f64,
    /// The heights the table was worked out with.
    pub layer_height: f64,
    pub first_layer_height: f64,
    /// The two fields as typed.
    pub lh_text: String,
    pub first_text: String,
    pub error: Option<String>,
    /// The scene the table was asked for.
    pub asked: Option<(String, u64)>,
    /// How many tables came back, for tests.
    pub answers: u64,
    /// The table is wanted at the top layer when it comes (the switch was just turned on).
    fresh: bool,
    /// Where the label of the layer was drawn last (for tests).
    pub label_at: std::sync::Arc<std::sync::Mutex<Option<Rect>>>,
}

impl LayersState {
    pub fn count(&self) -> usize {
        self.tops.len()
    }

    /// The top of the layer in front.
    pub fn top(&self) -> Option<f64> {
        self.tops.get(self.layer.checked_sub(1)?).copied()
    }

    /// The cut the picture makes now, if the preview is on and has a table.
    pub fn view(&self) -> Option<LayerView> {
        if !self.on {
            return None;
        }
        let top = self.top()?;
        let bottom = if self.layer <= 1 {
            0.0
        } else {
            self.tops[self.layer - 2]
        };
        Some(LayerView {
            bottom,
            top,
            mid: 0.5 * (bottom + top),
            ghost: !self.ghost_off,
        })
    }

    /// The label at the handle.
    pub fn label(&self) -> String {
        format!(
            "Layer {}  {:.2} mm",
            self.layer,
            self.top().unwrap_or_default()
        )
    }
}

// ---------------------------------------------------------------------------- the slider

/// The slider's track in the 3D view: x, and y of the top and the bottom end.
pub fn track(view: Rect) -> (f32, f32, f32) {
    let top = view.top() + SLIDER_TOP;
    let bottom = (view.bottom() - SLIDER_BOTTOM).max(top + 40.0);
    (view.right() - SLIDER_RIGHT, top, bottom)
}

/// The layer (1 to `count`) a pointer at height `y` of the screen picks: the bottom end of the
/// track is layer 1, the top end the last layer, the layers evenly between.
pub fn layer_at(y: f32, top: f32, bottom: f32, count: usize) -> usize {
    if count <= 1 {
        return 1;
    }
    let frac = f64::from((bottom - y) / (bottom - top)).clamp(0.0, 1.0);
    1 + (frac * (count - 1) as f64).round() as usize
}

/// Where the handle of `layer` stands on the track.
pub fn y_of(layer: usize, top: f32, bottom: f32, count: usize) -> f32 {
    if count <= 1 {
        return bottom;
    }
    let frac = (layer.clamp(1, count) - 1) as f32 / (count - 1) as f32;
    bottom - frac * (bottom - top)
}

// ---------------------------------------------------------------------------- the picture

/// The part of a face below (`below`) or above the plane at height `z`: triangles cut where the
/// plane runs through them (positions and normals worked out along the cut edge).
pub fn clip_face(f: &FaceMesh, z: f64, below: bool) -> Option<FaceMesh> {
    clip_face_with(f, z, below, false)
}

/// [`clip_face`]; with `drop_cap_level` the upward-facing pieces lying on the plane are left out
/// of the part below as well: the cut face is drawn there, solid at the same height, and two solid
/// faces on one place fight in the picture (z-fighting).
pub fn clip_face_with(f: &FaceMesh, z: f64, below: bool, drop_cap_level: bool) -> Option<FaceMesh> {
    let p = |k: u32| {
        let o = k as usize * 3;
        [f.positions[o], f.positions[o + 1], f.positions[o + 2]]
    };
    let n = |k: u32, tri: [[f64; 3]; 3]| {
        let o = k as usize * 3;
        match f.normals.get(o..o + 3) {
            Some(s) => [s[0], s[1], s[2]],
            None => {
                let u = [0, 1, 2].map(|c| tri[1][c] - tri[0][c]);
                let v = [0, 1, 2].map(|c| tri[2][c] - tri[0][c]);
                let c = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-300);
                c.map(|x| x / l)
            }
        }
    };
    let side = |q: [f64; 3]| if below { z - q[2] } else { q[2] - z };
    let mut positions: Vec<f64> = Vec::new();
    let mut normals: Vec<f64> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for t in f.indices.as_chunks::<3>().0 {
        let tri = [p(t[0]), p(t[1]), p(t[2])];
        let vs: Vec<([f64; 3], [f64; 3])> = (0..3).map(|c| (tri[c], n(t[c], tri))).collect();
        // Sutherland-Hodgman against the one plane
        let mut poly: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(4);
        for c in 0..3 {
            let (a, b) = (vs[c], vs[(c + 1) % 3]);
            let (da, db) = (side(a.0), side(b.0));
            if da >= 0.0 {
                poly.push(a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let u = da / (da - db);
                let mix = |x: [f64; 3], y: [f64; 3]| [0, 1, 2].map(|k| x[k] + u * (y[k] - x[k]));
                let mut nn = mix(a.1, b.1);
                let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt();
                if l > 1e-12 {
                    nn = nn.map(|x| x / l);
                }
                let mut q = mix(a.0, b.0);
                q[2] = z;
                poly.push((q, nn));
            }
        }
        if poly.len() < 3 {
            continue;
        }
        // Above the plane means above it: a piece lying on the plane (the top face of a body
        // at its last layer, a shelf at the layer's height) is printed, so it belongs to the
        // solid part only. In the ghost it would lie on that solid face, and the see-through
        // pass draws over a solid face in the same place.
        if !below && poly.iter().all(|(q, _)| side(*q) <= ON_PLANE) {
            continue;
        }
        if below
            && drop_cap_level
            && poly
                .iter()
                .all(|(q, nn)| (q[2] - z).abs() <= ON_PLANE && nn[2] > 0.5)
        {
            continue;
        }
        let base = (positions.len() / 3) as u32;
        for (q, nn) in &poly {
            positions.extend(q);
            normals.extend(nn);
        }
        for k in 1..poly.len() as u32 - 1 {
            indices.extend([base, base + k, base + k + 1]);
        }
    }
    if indices.is_empty() {
        return None;
    }
    Some(FaceMesh {
        deflection: f.deflection,
        positions,
        normals,
        indices,
    })
}

fn lighter(c: [u8; 3]) -> [u8; 3] {
    c.map(|v| (u16::from(v) + (255 - u16::from(v)) * 45 / 100) as u8)
}

/// The bodies of the plate as the layer view draws them: what is under the layer's top solid, the
/// cut face of each body (light, at the top of the layer, sampled at its middle), and what is
/// above as a translucent ghost.
pub fn layered(bodies: Vec<Body>, lv: &LayerView, tag: u64) -> Vec<Body> {
    let mut out = Vec::with_capacity(bodies.len() * 2);
    let (mut ghost_id, mut cap_id) = (GHOST_FROM, CAP_FROM);
    for b in bodies {
        let cap = crate::printview::cap_faces(std::slice::from_ref(&b), lv.mid);
        let has_cap = cap.is_some();
        let part = |below: bool| -> Vec<Option<FaceMesh>> {
            b.faces
                .iter()
                .flatten()
                .filter_map(|f| clip_face_with(f, lv.top, below, below && has_cap))
                .map(Some)
                .collect()
        };
        let low = part(true);
        let high = if lv.ghost { part(false) } else { Vec::new() };
        if let Some(mut cap) = cap {
            // the cut face lies at the top of the layer
            for p in cap.positions.as_chunks_mut::<3>().0 {
                p[2] = lv.top;
            }
            out.push(Body {
                id: cap_id,
                name: format!("{} (layer)", b.name),
                colour: lighter(b.colour),
                revision: tag ^ u64::from(cap_id),
                faces: vec![Some(cap)],
                edges: Vec::new(),
                surface: None,
                face_surfaces: Default::default(),
            });
            cap_id += 1;
        }
        if !high.is_empty() {
            out.push(Body {
                id: ghost_id,
                name: format!("{} (ghost)", b.name),
                colour: b.colour,
                revision: tag ^ u64::from(ghost_id),
                faces: high,
                edges: Vec::new(),
                surface: Some(Surface {
                    opacity: GHOST_OPACITY,
                    ..Default::default()
                }),
                face_surfaces: Default::default(),
            });
            ghost_id += 1;
        }
        if !low.is_empty() {
            out.push(Body {
                faces: low,
                edges: Vec::new(),
                revision: tag ^ u64::from(b.id),
                ..b
            });
        }
    }
    out
}

impl Doc {
    /// Draw the plate cut at a layer (`Some`) or whole (`None`).
    pub fn set_print_layers(&mut self, view: Option<LayerView>) {
        if view == self.plate.layer_view {
            return;
        }
        self.plate.layer_view = view;
        if self.plate.view.is_some() {
            self.show_plate();
            self.bounds = sf_viewport::bounds_of(&self.bodies);
        }
        self.dirty = true;
    }
}

// ---------------------------------------------------------------------------- the Shell

impl Shell {
    /// The state of the layer preview of the document in front.
    pub fn print_layers(&self) -> Option<&LayersState> {
        self.docs.get(self.active).map(|d| &d.plate.layers_ui)
    }

    fn layers_mut(&mut self) -> Option<&mut LayersState> {
        self.docs
            .get_mut(self.active)
            .map(|d| &mut d.plate.layers_ui)
    }

    /// Switch the layer preview on or off (what its check box does). On: the plate is shown, the
    /// cut view of Show cuts is put away, the layer table is asked for and the top layer is in
    /// front.
    pub fn print_layers_switch(&mut self, on: bool) {
        let Some(l) = self.layers_mut() else {
            return;
        };
        if l.on == on {
            return;
        }
        l.on = on;
        l.error = None;
        if on {
            l.fresh = true;
            l.asked = None;
            self.print.support.cavity.cuts_on = false;
            self.print_cuts_apply(false);
            self.print.colour.on_plate = true;
            self.print_request();
            self.print_send("print.layers", json!({}));
        } else if let Some(d) = self.docs.get_mut(self.active) {
            d.set_print_layers(None);
        }
    }

    /// Step the layer in front by `by` layers (negative: down), within the table.
    pub fn print_layers_step(&mut self, by: i64) {
        if let Some(l) = self.layers_mut() {
            let to = (l.layer as i64 + by).clamp(1, l.count().max(1) as i64) as usize;
            l.layer = to;
        }
    }

    /// Put the layer in front at `n` (1 to the count).
    pub fn print_layers_goto(&mut self, n: usize) {
        if let Some(l) = self.layers_mut() {
            l.layer = n.clamp(1, l.count().max(1));
        }
    }

    /// Send the typed layer heights to the recipe (the Apply button).
    pub fn print_layers_apply(&mut self) {
        let Some(l) = self.layers_mut() else {
            return;
        };
        let parse = |t: &str| t.trim().replace(',', ".").parse::<f64>().ok();
        let (Some(h), Some(f)) = (parse(&l.lh_text), parse(&l.first_text)) else {
            l.error = Some("Type the layer heights as numbers, in mm.".into());
            return;
        };
        l.error = None;
        // (a change of the recipe is a new scene: the table is asked for again by the overlay)
        self.print_send(
            "print.layers_set",
            json!({"layer_height": h, "first_layer_height": f}),
        );
    }

    /// The answers of `print.layers` and `print.layers_set`. `true`: it was one of them.
    pub(crate) fn print_layers_answered(&mut self, name: &str, result: &Value) -> bool {
        if name != "print.layers" && name != "print.layers_set" {
            return false;
        }
        let ok = result["ok"] == json!(true);
        let id = result["result"]["doc"].as_str();
        let at = id
            .and_then(|id| self.docs.iter().position(|d| d.id.as_deref() == Some(id)))
            .unwrap_or(self.active);
        let Some(l) = self.docs.get_mut(at).map(|d| &mut d.plate.layers_ui) else {
            return true;
        };
        if !ok {
            l.error = Some(
                result["error"]["message"]
                    .as_str()
                    .unwrap_or("The layers could not be worked out.")
                    .to_owned(),
            );
            return true;
        }
        if name == "print.layers_set" {
            l.error = None;
            return true;
        }
        let r = &result["result"];
        let old_top = l.top();
        l.tops = r["tops"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        l.height = r["height"].as_f64().unwrap_or(0.0);
        let (lh, first) = (
            r["layer_height"].as_f64().unwrap_or(0.2),
            r["first_layer_height"].as_f64().unwrap_or(0.2),
        );
        if l.lh_text.is_empty() || lh != l.layer_height || first != l.first_layer_height {
            l.lh_text = nice_text(lh);
            l.first_text = nice_text(first);
        }
        l.layer_height = lh;
        l.first_layer_height = first;
        l.answers += 1;
        let count = l.count();
        if l.fresh || l.layer == 0 {
            l.layer = count;
            l.fresh = false;
        } else if let Some(t) = old_top {
            // the same height as before, in the new table
            l.layer = l
                .tops
                .iter()
                .position(|&x| x >= t - 1e-6)
                .map_or(count, |k| k + 1);
        }
        l.layer = l.layer.clamp(1, count.max(1));
        true
    }

    /// The panel of the sidebar section "Layers".
    pub fn print_layers_panel(&mut self, ui: &mut egui::Ui) {
        let usable = self.print_part().is_some();
        let (mut on, ghost_off) = self
            .print_layers()
            .map_or((false, false), |l| (l.on, l.ghost_off));
        let r = crate::theme::paint::check_enabled(
            ui,
            usable,
            egui::Checkbox::new(&mut on, "Layer preview"),
        );
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, usable, on, "Layer preview"));
        let why = (!usable).then_some("Needs a part: open or make one");
        crate::tips::on(r, "print:Layer preview", "Layer preview", why);
        if usable && on != self.print_layers().is_some_and(|l| l.on) {
            self.print_layers_switch(on);
        }
        let Some(l) = self.print_layers().cloned() else {
            return;
        };
        if !l.on {
            ui.label(
                RichText::new(
                    "Shows where the layers of a chosen height fall, with a slider through them. It is not a slicer: no toolpaths.",
                )
                .weak()
                .small(),
            );
            return;
        }
        ui.label(format!("{} layers, {:.2} mm tall", l.count(), l.height));
        let (mut lh, mut first, mut ghost) = (l.lh_text.clone(), l.first_text.clone(), !ghost_off);
        let mut apply = false;
        ui.horizontal_wrapped(|ui| {
            for (label, text) in [("Layer height", &mut lh), ("First layer", &mut first)] {
                ui.label(format!("{label} (mm)"));
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(46.0));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
                let key = if label == "Layer height" {
                    "print:Layer height"
                } else {
                    "print:First layer height"
                };
                crate::tips::on(r, key, label, None);
            }
            let b = ui.button("Apply");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Apply layers"));
            apply = crate::tips::on(b, "print:Apply layers", "Apply layers", None).clicked();
        });
        let r = crate::theme::paint::checkbox(ui, &mut ghost, "Ghost of the model above");
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, ghost, "Layer ghost"));
        crate::tips::on(r, "print:Layer ghost", "Layer ghost", None);
        if let Some(e) = &l.error {
            ui.label(RichText::new(e).color(ui.visuals().warn_fg_color));
        }
        ui.label(
            RichText::new(
                "Slider at the right edge of the 3D view. Up and down arrows or the mouse wheel step one layer; Home and End jump to the first and the last.",
            )
            .weak()
            .small(),
        );
        if let Some(s) = self.layers_mut() {
            s.lh_text = lh;
            s.first_text = first;
            s.ghost_off = !ghost;
        }
        if apply {
            self.print_layers_apply();
        }
    }

    /// Drawn over the 3D view: the layer slider with its label, and the keys and the wheel that
    /// step it. Also keeps the picture cut at the layer in front.
    pub fn print_layers_overlay(&mut self, ui: &mut egui::Ui, rect: Rect, i: usize) {
        if i != self.active {
            return;
        }
        // only on the Print tab: the slider and the cut picture stayed in the view after a switch
        // to another tab (seen in a real window); the switch stays on for the way back
        let wanted = self.on_print_tab()
            && self.print_part().is_some()
            && self.docs.get(i).is_some_and(|d| d.plate.layers_ui.on);
        if !wanted {
            if let Some(d) = self.docs.get_mut(i)
                && d.plate.layer_view.is_some()
            {
                d.set_print_layers(None);
            }
            return;
        }
        // the table follows the document
        let key = self.docs[i]
            .id
            .clone()
            .map(|id| (id, self.docs[i].scene_gen));
        if key != self.docs[i].plate.layers_ui.asked {
            self.docs[i].plate.layers_ui.asked = key;
            self.print_send("print.layers", json!({}));
        }
        let count = self.docs[i].plate.layers_ui.count();
        if count == 0 {
            return;
        }
        let (x, top, bottom) = track(rect);
        // the pointer, the keys and the wheel
        let grip = Rect::from_min_max(
            Pos2::new(x - GRIP, top - 12.0),
            Pos2::new(x + GRIP, bottom + 12.0),
        );
        let resp = ui.interact(
            grip,
            egui::Id::new(("layer-slider", i)),
            Sense::click_and_drag(),
        );
        let mut layer = self.docs[i].plate.layers_ui.layer;
        if (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
            && let Some(p) = resp
                .interact_pointer_pos()
                .or_else(|| ui.input(|inp| inp.pointer.interact_pos()))
        {
            layer = layer_at(p.y, top, bottom, count);
        }
        let typing = ui.ctx().egui_wants_keyboard_input();
        let over = ui
            .input(|inp| inp.pointer.hover_pos())
            .is_some_and(|p| rect.contains(p));
        if resp.hovered() {
            // one step for each notch of the wheel
            let wheel: f32 = ui.input(|inp| {
                inp.raw
                    .events
                    .iter()
                    .map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } => delta.y,
                        _ => 0.0,
                    })
                    .sum()
            });
            if wheel > 0.0 {
                layer += 1;
            } else if wheel < 0.0 {
                layer = layer.saturating_sub(1);
            }
        }
        if over && !typing {
            use egui::{Key, Modifiers};
            ui.input_mut(|inp| {
                if inp.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    layer += 1;
                }
                if inp.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    layer = layer.saturating_sub(1);
                }
                if inp.consume_key(Modifiers::NONE, Key::Home) {
                    layer = 1;
                }
                if inp.consume_key(Modifiers::NONE, Key::End) {
                    layer = count;
                }
            });
        }
        let layer = layer.clamp(1, count);
        self.docs[i].plate.layers_ui.layer = layer;
        let view = self.docs[i].plate.layers_ui.view();
        self.docs[i].set_print_layers(view);
        let label = self.docs[i].plate.layers_ui.label();
        // drawing
        resp.widget_info(|| {
            let mut w = WidgetInfo::labeled(WidgetType::Slider, true, "Layer slider");
            w.value = Some(layer as f64);
            w
        });
        let resp = crate::tips::on(resp, "print:Layer slider", "Layer slider", None);
        let painter = ui.painter_at(rect);
        let hy = y_of(layer, top, bottom, count);
        let tk = crate::theme::tokens_of(ui);
        let rail = tk.border_strong;
        let accent = tk.accent;
        painter.line_segment(
            [Pos2::new(x, top), Pos2::new(x, bottom)],
            egui::Stroke::new(4.0, rail),
        );
        painter.line_segment(
            [Pos2::new(x, hy), Pos2::new(x, bottom)],
            egui::Stroke::new(4.0, accent),
        );
        let lit = resp.hovered() || resp.dragged();
        painter.circle_filled(
            Pos2::new(x, hy),
            if lit { 10.0 } else { 8.0 },
            tk.text_strong,
        );
        painter.circle_stroke(
            Pos2::new(x, hy),
            if lit { 10.0 } else { 8.0 },
            egui::Stroke::new(2.0, accent),
        );
        let font = egui::FontId::proportional(13.0);
        let ink = ui.visuals().text_color();
        painter.text(
            Pos2::new(x + 6.0, top - 16.0),
            egui::Align2::CENTER_BOTTOM,
            count.to_string(),
            font.clone(),
            ink,
        );
        painter.text(
            Pos2::new(x + 6.0, bottom + 16.0),
            egui::Align2::CENTER_TOP,
            "1",
            font.clone(),
            ink,
        );
        let g = painter.layout_no_wrap(label, font, ink);
        let at = Pos2::new(x - 16.0 - g.size().x, hy - g.size().y / 2.0);
        self.docs[i]
            .plate
            .layers_ui
            .label_at
            .lock()
            .map(|mut l| *l = Some(Rect::from_min_size(at, g.size()).expand(4.0)))
            .ok();
        painter.rect_filled(
            Rect::from_min_size(at, g.size()).expand(4.0),
            4.0,
            ui.visuals().window_fill().gamma_multiply(0.9),
        );
        painter.galley(at, g, ink);
    }
}

/// A height as it is typed: no trailing zeros.
fn nice_text(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

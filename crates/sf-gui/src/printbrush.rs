//! The brush of the Print window (filament zones): with Region mode "Brush" and Paint on, a
//! left drag on the model paints a round brush stroke. The circle follows the pointer on the
//! surface, the stroke so far is drawn in the slot's colour, and when the button goes up the
//! stroke is sent as one command (`print.region_add` for the first drag, `print.region_stroke_add`
//! for the next ones, or with Erase on to take paint away): one drag is one step for Undo. The
//! points are sent in the body's own modelled coordinates, so the window turns a point seen on
//! the plate back through the body's placement. Nothing is cut here; the session does it, and
//! "Show on plate" draws the cut parts.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use serde_json::{Value, json};

use crate::shell::Shell;

type V3 = [f64; 3];

/// A number field of the colour section: the ui, the value, its name, its tip key and its range.
pub type DragField = dyn Fn(&mut egui::Ui, &mut f64, &str, &str, std::ops::RangeInclusive<f64>);

/// A brush dab seen in the 3D view: where it is (as drawn) and which way the surface faces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dab {
    pub point: V3,
    pub normal: V3,
}

/// What the brush holds between frames.
pub struct BrushState {
    /// Paint is on: the left button paints on the model.
    pub paint: bool,
    /// Drags take paint away.
    pub erase: bool,
    pub radius: f64,
    /// The region the next drags go to: its number, body and slot.
    pub region: Option<(u32, String, u32)>,
    /// A drag is going on, on this body.
    pub stroking: Option<String>,
    /// The stroke so far: as drawn (for the picture) and in the body's own coordinates.
    pub shown: Vec<Dab>,
    pub local: Vec<V3>,
    /// The surface under the pointer.
    pub hover: Option<Dab>,
    /// A `print.region_add` is on its way: strokes made meanwhile wait for its number.
    pub creating: bool,
    pub queued: Vec<(Vec<V3>, f64, bool)>,
    /// How many strokes were sent, for tests.
    pub sent: u32,
}

impl Default for BrushState {
    fn default() -> Self {
        BrushState {
            paint: false,
            erase: false,
            radius: 3.0,
            region: None,
            stroking: None,
            shown: Vec::new(),
            local: Vec::new(),
            hover: None,
            creating: false,
            queued: Vec::new(),
            sent: 0,
        }
    }
}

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
fn unit(a: V3) -> Option<V3> {
    let l = dot(a, a).sqrt();
    (l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// The outward-facing normal of the triangle of `body` the ray meets at `distance`.
fn normal_at(body: &sf_viewport::Body, o: V3, d: V3, distance: f64) -> Option<V3> {
    let mut best: Option<(f64, V3)> = None;
    for face in body.faces.iter().flatten() {
        let at = |i: u32| {
            let k = i as usize * 3;
            [
                face.positions[k],
                face.positions[k + 1],
                face.positions[k + 2],
            ]
        };
        for t in face.indices.as_chunks::<3>().0 {
            let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
            let (e1, e2) = (sub(b, a), sub(c, a));
            let p = cross(d, e2);
            let det = dot(e1, p);
            if det.abs() < 1e-14 {
                continue;
            }
            let s = sub(o, a);
            let u = dot(s, p) / det;
            let q = cross(s, e1);
            let v = dot(d, q) / det;
            if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
                continue;
            }
            let dist = dot(e2, q) / det;
            let err = (dist - distance).abs();
            if best.is_none_or(|(e, _)| err < e)
                && let Some(n) = unit(cross(e1, e2))
            {
                best = Some((err, n));
            }
        }
    }
    let (_, mut n) = best?;
    // facing the eye
    if dot(n, d) > 0.0 {
        n = [-n[0], -n[1], -n[2]];
    }
    Some(n)
}

impl Shell {
    /// Whether the left button paints now (Brush mode, Paint on, the Print window open).
    pub fn print_brush_wanted(&self) -> bool {
        self.show_print
            && self.print.open
            && self.print.brush.paint
            && self.print.colour.mode == "brush"
            && self.print_part().is_some()
    }

    /// Esc: a stroke going on is dropped; else Paint is switched off. `true`: it was used.
    pub fn print_brush_escape(&mut self) -> bool {
        if !self.print_brush_wanted() {
            return false;
        }
        if self.print.brush.stroking.is_some() {
            self.print_brush_cancel();
            self.status = "Brush: stroke dropped".into();
        } else {
            self.print.brush.paint = false;
            self.print.brush.hover = None;
            self.status = "Brush: paint off".into();
        }
        true
    }

    /// The body of the part a drawn body belongs to: the body itself, or a part of it cut for a
    /// region ("<body> - <region>").
    fn print_brush_body(&self, drawn: &str) -> Option<String> {
        let st = self.print.state.as_ref()?;
        let mut best: Option<String> = None;
        for b in st["bodies"].as_array()? {
            let n = b["body"].as_str()?;
            if (drawn == n || drawn.starts_with(&format!("{n} - ")))
                && best.as_ref().is_none_or(|x| n.len() > x.len())
                && b.get("translation").is_some()
            {
                best = Some(n.to_owned());
            }
        }
        best
    }

    /// A point as drawn, back to the body's own modelled coordinates.
    fn print_brush_local(&self, i: usize, body: &str, p: V3) -> Option<V3> {
        if !self.docs[i].on_plate() {
            return Some(p);
        }
        let st = self.print.state.as_ref()?;
        let b = st["bodies"]
            .as_array()?
            .iter()
            .find(|b| b["body"] == json!(body))?;
        let r = &b["rotation"];
        let t = &b["translation"];
        let f = |v: &Value| v.as_f64().unwrap_or(0.0);
        let q = [0, 1, 2].map(|k| p[k] - f(&t[k]));
        // back through the turn, then out of the print scale
        let s = b["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
        Some([0, 1, 2].map(|k| (f(&r[0][k]) * q[0] + f(&r[1][k]) * q[1] + f(&r[2][k]) * q[2]) / s))
    }

    /// The surface under the pointer: the body it is on, the dab as drawn.
    fn print_brush_pick(&self, i: usize, o: V3, dir: V3) -> Option<(String, Dab)> {
        let d = &self.docs[i];
        let hit = sf_viewport::ray_hit(
            d.bodies.iter().filter(|b| !d.hidden.contains(&b.id)),
            o,
            dir,
        )?;
        let body = d.bodies.iter().find(|b| b.id == hit.body)?;
        let name = self.print_brush_body(&body.name)?;
        let normal = normal_at(body, o, dir, hit.distance).unwrap_or([0.0, 0.0, 1.0]);
        Some((
            name,
            Dab {
                point: hit.point,
                normal,
            },
        ))
    }

    /// The pointer over the 3D view while the brush is on. `true` while a drag paints (the
    /// camera is left alone).
    pub fn print_brush_pointer(
        &mut self,
        i: usize,
        resp: &egui::Response,
        to_px: impl Fn(Pos2) -> (f32, f32),
        size: (u32, u32),
    ) -> bool {
        if i != self.active || !self.print_brush_wanted() {
            self.print.brush.hover = None;
            if self.print.brush.stroking.is_some() {
                self.print_brush_cancel();
            }
            return false;
        }
        let (pressed, down) = resp
            .ctx
            .input(|inp| (inp.pointer.primary_pressed(), inp.pointer.primary_down()));
        let ray = |s: &Shell, p: Pos2| {
            let (x, y) = to_px(p);
            s.docs[i].camera.ray(
                f64::from(x),
                f64::from(y),
                f64::from(size.0),
                f64::from(size.1),
            )
        };
        let pointer = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        let pick = pointer.filter(|p| resp.rect.contains(*p)).and_then(|p| {
            let (o, d) = ray(self, p);
            self.print_brush_pick(i, o, d)
        });
        self.print.brush.hover = pick.as_ref().map(|(_, d)| *d);
        if self.print.brush.stroking.is_none() {
            if pressed
                && resp.hovered()
                && let Some((body, dab)) = pick
            {
                self.print.brush.stroking = Some(body);
                self.print.brush.shown.clear();
                self.print.brush.local.clear();
                self.print_brush_add(i, dab);
                return true;
            }
            return false;
        }
        if down {
            if let Some((body, dab)) = pick
                && self.print.brush.stroking.as_deref() == Some(body.as_str())
            {
                let gap = (self.print.brush.radius * 0.3).max(0.2);
                let far = self.print.brush.shown.last().is_none_or(|l| {
                    dot(sub(l.point, dab.point), sub(l.point, dab.point)).sqrt() >= gap
                });
                if far {
                    self.print_brush_add(i, dab);
                }
            }
            true
        } else {
            self.print_brush_finish();
            true
        }
    }

    fn print_brush_add(&mut self, i: usize, dab: Dab) {
        let Some(body) = self.print.brush.stroking.clone() else {
            return;
        };
        if let Some(l) = self.print_brush_local(i, &body, dab.point) {
            self.print.brush.shown.push(dab);
            self.print.brush.local.push(l);
        }
    }

    fn print_brush_cancel(&mut self) {
        let b = &mut self.print.brush;
        b.stroking = None;
        b.shown.clear();
        b.local.clear();
    }

    /// The button went up: send the stroke.
    fn print_brush_finish(&mut self) {
        let Some(body) = self.print.brush.stroking.take() else {
            return;
        };
        let points = std::mem::take(&mut self.print.brush.local);
        self.print.brush.shown.clear();
        if points.is_empty() {
            return;
        }
        let radius = self.print.brush.radius;
        let erase = self.print.brush.erase;
        let slot = self.print.colour.slot;
        let have = self.print.brush.region.clone().filter(|(id, b, s)| {
            *b == body
                && (*s == slot || erase)
                && self
                    .print
                    .colour
                    .regions
                    .as_ref()
                    .and_then(|r| r["regions"].as_array())
                    .is_none_or(|a| a.iter().any(|r| r["id"] == json!(id)))
        });
        match have {
            Some((id, _, _)) => {
                self.print_brush_stroke_send(id, points, radius, erase);
            }
            None if erase => {
                self.status = "Brush: nothing painted yet to take away from".into();
            }
            None => {
                if self.print.brush.creating {
                    self.print.brush.queued.push((points, radius, false));
                    return;
                }
                self.print.brush.creating = true;
                self.print.brush.region = Some((0, body.clone(), slot));
                let depth = self.print.colour.depth;
                self.print_send(
                    "print.region_add",
                    json!({
                        "mode": "brush", "body": body, "slot": slot, "stroke": points,
                        "radius": radius, "depth": depth,
                    }),
                );
                self.print.brush.sent += 1;
                self.status = "Brush: making a colour region...".into();
            }
        }
    }

    fn print_brush_stroke_send(&mut self, id: u32, points: Vec<V3>, radius: f64, erase: bool) {
        if id == 0 {
            // the region is still being made: wait for its number
            self.print.brush.queued.push((points, radius, erase));
            return;
        }
        self.print_send(
            "print.region_stroke_add",
            json!({"id": id, "stroke": points, "radius": radius, "erase": erase}),
        );
        self.print.brush.sent += 1;
        self.status = if erase {
            "Brush: taking paint away...".into()
        } else {
            "Brush: painting...".into()
        };
    }

    /// The answer of `print.region_add`: the brush region made by a drag is the one the next
    /// drags go to. Strokes made meanwhile are sent now.
    pub fn print_brush_made(&mut self, r: &Value) {
        if !self.print.brush.creating {
            return;
        }
        self.print.brush.creating = false;
        let added = r["added"].as_u64().unwrap_or(0) as u32;
        let slot = r["regions"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["id"] == json!(added)))
            .and_then(|x| x["slot"].as_u64())
            .unwrap_or(0) as u32;
        if let Some((_, body, s)) = self.print.brush.region.clone() {
            self.print.brush.region =
                (added > 0).then_some((added, body, if slot > 0 { slot } else { s }));
        }
        let queued = std::mem::take(&mut self.print.brush.queued);
        if let Some((id, _, _)) = self.print.brush.region.clone() {
            for (p, rad, erase) in queued {
                self.print_brush_stroke_send(id, p, rad, erase);
            }
        }
    }

    /// Paint switches Show on plate on, so the regions are drawn cut out in their colours.
    pub fn print_brush_show_plate(&mut self, send: &mut Vec<(&'static str, Value)>) {
        if !self.print.colour.on_plate {
            self.print.colour.on_plate = true;
            send.push(("print.get", json!({})));
        }
    }

    /// The brush's own controls in the colour section: radius, depth, Paint, Erase, New region.
    pub fn print_brush_controls(&mut self, ui: &mut egui::Ui, drag: &DragField) {
        use egui::{WidgetInfo, WidgetType};
        ui.horizontal_wrapped(|ui| {
            ui.label("Radius (mm)");
            let mut r = self.print.brush.radius;
            drag(
                ui,
                &mut r,
                "Brush radius",
                "print:Brush radius",
                0.2..=100.0,
            );
            self.print.brush.radius = r;
            ui.label("Depth (mm)");
            drag(
                ui,
                &mut self.print.colour.depth,
                "Region depth",
                "print:Region depth",
                0.1..=50.0,
            );
        });
        let mut notes: Vec<(&'static str, Value)> = Vec::new();
        ui.horizontal_wrapped(|ui| {
            let mut paint = self.print.brush.paint;
            let c = crate::theme::paint::checkbox(ui, &mut paint, "Paint");
            c.widget_info(|| {
                WidgetInfo::selected(WidgetType::Checkbox, true, paint, "Paint".to_owned())
            });
            crate::tips::on(c, "print:Brush paint", "Paint", None);
            if paint != self.print.brush.paint {
                self.print.brush.paint = paint;
                if paint {
                    self.print_brush_show_plate(&mut notes);
                } else {
                    self.print.brush.hover = None;
                }
            }
            let mut erase = self.print.brush.erase;
            let c = crate::theme::paint::checkbox(ui, &mut erase, "Erase");
            c.widget_info(|| {
                WidgetInfo::selected(WidgetType::Checkbox, true, erase, "Erase".to_owned())
            });
            crate::tips::on(c, "print:Brush erase", "Erase", None);
            self.print.brush.erase = erase;
            let b = ui.add_enabled(
                self.print.brush.region.is_some(),
                egui::Button::new("New region"),
            );
            b.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    self.print.brush.region.is_some(),
                    "New region",
                )
            });
            if crate::tips::on(b, "print:Brush new region", "New region", None).clicked() {
                self.print.brush.region = None;
            }
        });
        let line = match (&self.print.brush.region, self.print.brush.paint) {
            (Some((id, _, _)), true) => {
                format!("Painting on region {id}: drag over the model (Esc stops)")
            }
            (None, true) => {
                "Drag over the model: the first drag makes a new region (Esc stops)".to_owned()
            }
            (_, false) => "Turn Paint on, then drag over the model".to_owned(),
        };
        ui.label(egui::RichText::new(line).weak());
        // Show on plate was switched on: ask for the regions to draw
        for (n, a) in notes {
            self.print_send(n, a);
        }
    }

    /// The circle on the surface under the pointer and the stroke so far, over the 3D view.
    pub fn print_brush_overlay(&self, ui: &egui::Ui, view: Rect, i: usize) {
        if i != self.active || !self.print_brush_wanted() {
            return;
        }
        let doc = &self.docs[i];
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let to = |p: V3| {
            doc.camera
                .project(p, w, h)
                .map(|(x, y, _)| egui::pos2(view.left() + x as f32, view.top() + y as f32))
        };
        let ring = |d: &Dab, radius: f64| -> Vec<Pos2> {
            let n = d.normal;
            let helper = if n[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let u = unit(cross(n, helper)).unwrap_or([1.0, 0.0, 0.0]);
            let v = cross(n, u);
            (0..48)
                .filter_map(|k| {
                    let a = f64::from(k) / 48.0 * std::f64::consts::TAU;
                    let p = [0, 1, 2].map(|c| {
                        d.point[c]
                            + radius * (a.cos() * u[c] + a.sin() * v[c])
                            + n[c] * radius * 0.01
                    });
                    to(p)
                })
                .collect()
        };
        let painter = ui.painter_at(view);
        let radius = self.print.brush.radius;
        let [r, g, b] =
            crate::printcolour::slot_rgb(self.print.state.as_ref(), self.print.colour.slot);
        let ink = if self.print.brush.erase {
            crate::theme::tokens_of(ui).text
        } else {
            Color32::from_rgb(r, g, b)
        };
        // the stroke so far: a filled circle for each dab
        for d in &self.print.brush.shown {
            let pts = ring(d, radius);
            if pts.len() == 48 {
                painter.add(egui::Shape::convex_polygon(
                    pts,
                    Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 70),
                    Stroke::NONE,
                ));
            }
        }
        if let Some(d) = &self.print.brush.hover {
            let pts = ring(d, radius);
            if pts.len() == 48 {
                painter.add(egui::Shape::closed_line(
                    pts.clone(),
                    Stroke::new(3.0, Color32::from_black_alpha(140)),
                ));
                painter.add(egui::Shape::closed_line(pts, Stroke::new(1.5, ink)));
            }
        }
    }
}

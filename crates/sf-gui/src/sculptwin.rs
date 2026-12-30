//! The smaller windows of the Sculpt tab: the brush panel, the stretched areas, the loose
//! anchors, the frame sizes, and the health check with the exports (F14.2).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::sculptui::{Brush, Falloff, SculptUi, W_FRAME, W_HEALTH, W_LOOSE, W_STRETCH, Where};
use crate::shell::Shell;

fn tipped(r: egui::Response, key: &str, title: &str) -> egui::Response {
    crate::tips::on(r, &format!("sculpt:{key}"), title, None)
}

fn button(ui: &mut egui::Ui, label: &str, key: &str, enabled: bool) -> bool {
    let b = ui.add_enabled(enabled, egui::Button::new(label));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    tipped(b, key, label).clicked()
}

fn check(ui: &mut egui::Ui, value: &mut bool, label: &str, key: &str) -> bool {
    let r = crate::theme::paint::checkbox(ui, value, label);
    tipped(r, key, label).changed()
}

/// The most of the height over the 3D view the brush bar takes (with its frame); what does not
/// fit scrolls inside it.
pub const BAR_SHARE: f32 = 0.3;

/// Set while a group of the brush bar was laid out without its width known.
const UNSETTLED: &str = "sculpt_bar_unsettled";

/// Controls that stay on one row of a wrapping row (a slider with its number and name, a label
/// with its box): when they do not fit in what is left of the row, they start the next one.
/// (A wrapping row wraps single widgets only; a group of them ran out of the panel.) The width
/// they took is remembered from the frame before.
fn together(ui: &mut egui::Ui, key: &str, add: impl FnOnce(&mut egui::Ui)) {
    let id = ui.id().with(("together", key));
    let wide: Option<f32> = ui.ctx().data(|d| d.get_temp(id));
    let at_start = ui.cursor().min.x <= ui.max_rect().min.x + 0.5;
    if wide.is_none() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(UNSETTLED), true));
    }
    if let Some(w) = wide
        && !at_start
        && ui.available_size_before_wrap().x < w
    {
        ui.end_row();
    }
    let r = ui.scope(add).response;
    ui.ctx().data_mut(|d| d.insert_temp(id, r.rect.width()));
}

fn text_edit(ui: &mut egui::Ui, text: &mut String, name: &str, width: f32) -> egui::Response {
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(width));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    r
}

fn error_line(ui: &mut egui::Ui, e: Option<&String>) {
    if let Some(e) = e {
        ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
    }
}

/// A group of points of the skin that were stretched past the limit, joined by edges.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub points: usize,
    pub max_ratio: f64,
    pub centre: [f64; 3],
    pub radius: f64,
}

/// The stretched areas of a skin: points whose stretch ratio is above `threshold`, grouped by
/// the triangle edges that join them. Biggest first.
pub fn stretched_areas(
    points: &[[f64; 3]],
    triangles: &[[u32; 3]],
    ratio: &[f64],
    threshold: f64,
) -> Vec<Area> {
    let n = points.len().min(ratio.len());
    let hot: Vec<bool> = (0..n).map(|i| ratio[i] > threshold).collect();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for t in triangles {
        let t = t.map(|i| i as usize);
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if a < n && b < n && hot[a] && hot[b] {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent[ra] = rb;
                }
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (i, &is_hot) in hot.iter().enumerate() {
        if is_hot {
            let r = find(&mut parent, i);
            groups.entry(r).or_default().push(i);
        }
    }
    let mut out: Vec<Area> = groups
        .into_values()
        .map(|g| {
            let k = g.len() as f64;
            let mut c = [0.0; 3];
            for &i in &g {
                for a in 0..3 {
                    c[a] += points[i][a] / k;
                }
            }
            let radius = g
                .iter()
                .map(|&i| {
                    (0..3)
                        .map(|a| (points[i][a] - c[a]).powi(2))
                        .sum::<f64>()
                        .sqrt()
                })
                .fold(0.0, f64::max);
            Area {
                points: g.len(),
                max_ratio: g.iter().map(|&i| ratio[i]).fold(0.0, f64::max),
                centre: c,
                radius,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.points
            .cmp(&a.points)
            .then(b.max_ratio.total_cmp(&a.max_ratio))
    });
    out
}

/// Parse a number typed in a box: a dot or a comma, spaces round it.
pub fn parse_number(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', ".");
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

impl Shell {
    pub fn sculpt_windows(&mut self, ctx: &egui::Context) {
        self.sculpt_stretch_window(ctx);
        self.sculpt_loose_window(ctx);
        self.sculpt_frame_window(ctx);
        self.sculpt_health_window(ctx);
    }

    /// The brush bar above the 3D view: the settings of the brush in use. It takes room from the
    /// view (it is not laid over the model). It is there whenever the Sculpt tab of a part with
    /// a sculpt is in front, with a brush in the hand or not (the settings are for the next
    /// brush then), and it keeps the tallest height it had: a bar that came and went with the
    /// brush changed the size of the view, and the camera the program framed was framed again
    /// for the new size, so the skin moved away from under the pointer (real-window run 8).
    ///
    /// Its controls go on the next row when the row is full (a slider with its number and name
    /// is kept together), and it takes at most [`BAR_SHARE`] of the height `reserve` points
    /// above the bottom leave: what does not fit scrolls inside the bar, so a small window keeps
    /// a 3D view to sculpt in (real-window run 9: at 150 % in 1000 x 720 the bar took all of it,
    /// and its rows ran out of the panel).
    pub fn sculpt_brush_bar(&mut self, ui: &mut egui::Ui, reserve: f32) {
        let brush = self.sculpt.brush;
        let mut off = false;
        let mut mask_sends: Vec<Value> = Vec::new();
        // a new width lays the rows out anew: the height kept is for this width
        let width = ui.available_width();
        if (width - self.sculpt.bar_w).abs() > 0.5 {
            self.sculpt.bar_w = width;
            self.sculpt.bar_h = 0.0;
        }
        let min_h = self.sculpt.bar_h;
        let frame = egui::Frame::group(ui.style());
        let margins = frame.total_margin().sum().y;
        let total = (ui.available_height() - reserve).max(0.0);
        let row = ui.spacing().interact_size.y;
        let cap = (total * BAR_SHARE - margins).max(row);
        let inner = frame.show(ui, |ui| {
            // a slider with its number and name fits in the width of the bar (wider, it made the
            // bar and the view under it wider than the panel, by how wide the widest one was)
            let narrow = ui.available_width() - 4.0 * ui.spacing().interact_size.x;
            let s = ui.spacing_mut();
            s.slider_width = s.slider_width.min(narrow).max(40.0);
            egui::ScrollArea::vertical()
                .id_salt("sculpt_brush_bar")
                .max_height(cap)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_height(min_h);
                    self.sculpt_bar_rows(ui, brush, &mut off, &mut mask_sends);
                    ui.min_rect().height()
                })
                .inner
        });
        // (a first pass, before the widths of the groups are known, lays them out too narrow
        // and too high: its height is not kept)
        let unsettled = ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::new(UNSETTLED)))
            .unwrap_or(false);
        if unsettled {
            ui.ctx().request_repaint();
        } else {
            self.sculpt.bar_h = self.sculpt.bar_h.max(inner.inner);
        }
        self.sculpt.bar_rect = Some(inner.response.rect);
        self.sculpt.bar_layout = Some(self.layout);
        for a in mask_sends {
            self.sculpt_send("sculpt.mask_set", a, Where::Brush);
        }
        if off {
            self.sculpt.brush = None;
            self.status = "Sculpting is off: the left button turns the view".into();
        }
    }

    fn sculpt_bar_rows(
        &mut self,
        ui: &mut egui::Ui,
        brush: Option<Brush>,
        off: &mut bool,
        mask_sends: &mut Vec<Value>,
    ) {
        ui.horizontal_wrapped(|ui| {
            match brush {
                Some(b) => {
                    ui.label(RichText::new(format!("Brush: {}", b.label())).strong());
                    if let Some(l) = self.sculpt.layer.clone() {
                        ui.label(format!("on layer {l}"));
                    } else {
                        ui.label(
                            RichText::new("add a layer first (Layers)")
                                .color(crate::theme::tokens_of(ui).warning),
                        );
                    }
                }
                None => {
                    ui.label(RichText::new("Brush: none").strong());
                    ui.label("pick one in the Brushes group");
                }
            }
            together(ui, "stop", |ui| {
                if button(ui, "Stop sculpting", "Stop sculpting", brush.is_some()) {
                    *off = true;
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            together(ui, "radius", |ui| {
                let r = crate::theme::paint::slider(
                    ui,
                    egui::Slider::new(&mut self.sculpt.radius, 0.5..=60.0)
                        .text("Radius")
                        .suffix(" mm"),
                );
                tipped(r, "Radius", "Radius");
            });
            // (no brush yet: as for Draw, the first brush of the group)
            if matches!(brush, None | Some(Brush::Draw | Brush::Inflate)) {
                together(ui, "depth", |ui| {
                    let r = crate::theme::paint::slider(
                        ui,
                        egui::Slider::new(&mut self.sculpt.depth, 0.1..=20.0)
                            .text("Depth")
                            .suffix(" mm"),
                    );
                    tipped(r, "Depth", "Depth");
                });
            }
            together(ui, "strength", |ui| {
                let r = crate::theme::paint::slider(
                    ui,
                    egui::Slider::new(&mut self.sculpt.strength, 0.05..=1.0)
                        .text("Strength")
                        .fixed_decimals(2),
                );
                tipped(r, "Strength", "Strength");
            });
        });
        ui.horizontal_wrapped(|ui| {
            together(ui, "falloff", |ui| {
                ui.label("Falloff");
                let mut f = self.sculpt.falloff;
                let combo = egui::ComboBox::from_id_salt("sculpt_falloff")
                    .selected_text(f.label())
                    .show_ui(ui, |ui| {
                        for o in Falloff::ALL {
                            ui.selectable_value(&mut f, o, o.label());
                        }
                    });
                combo
                    .response
                    .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Falloff"));
                tipped(combo.response, "Falloff", "Falloff");
                self.sculpt.falloff = f;
            });
            together(ui, "cut in", |ui| {
                check(ui, &mut self.sculpt.cut_in, "Cut in", "Cut in");
            });
            together(ui, "collide", |ui| {
                check(
                    ui,
                    &mut self.sculpt.collide,
                    "Stop at surfaces",
                    "Stop at surfaces",
                );
            });
            together(ui, "mirror", |ui| {
                ui.label("Mirror");
                check(ui, &mut self.sculpt.symmetry[0], "Symmetry X", "Symmetry X");
            });
            for (k, n) in ["Y", "Z"].iter().enumerate() {
                together(ui, n, |ui| {
                    check(
                        ui,
                        &mut self.sculpt.symmetry[k + 1],
                        &format!("Symmetry {n}"),
                        &format!("Symmetry {n}"),
                    );
                });
            }
            together(ui, "radial", |ui| {
                let r = ui.add(
                    egui::DragValue::new(&mut self.sculpt.radial)
                        .range(1..=12)
                        .speed(0.1),
                );
                r.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, "Radial count"));
                tipped(r, "Radial count", "Radial count");
                ui.label("Radial count");
            });
            // (with every brush: the mask keeps all of them off, and buttons that came only
            // with the Mask brush made the bar a row taller and the view smaller)
            let l = self.sculpt.layer.clone();
            for (label, action) in [("Invert mask", "invert"), ("Clear mask", "clear")] {
                together(ui, label, |ui| {
                    if button(ui, label, label, l.is_some())
                        && let Some(l) = &l
                    {
                        mask_sends.push(json!({"layer": l, "action": action}));
                    }
                });
            }
        });
    }

    fn sculpt_stretch_window(&mut self, ctx: &egui::Context) {
        if !self.sculpt.stretch_open {
            return;
        }
        let areas = self.sculpt_areas();
        let mut sends: Vec<(&'static str, Value)> = Vec::new();
        let mut pick = None;
        let mut remesh_bad = false;
        let spot_bottom = self.sculpt_corners().2;
        egui::Window::new("Stretched areas")
            .id(egui::Id::new(W_STRETCH))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .default_pos(spot_bottom)
            // (inside the view when it has room: not over the ribbon or the status bar)
            .constrain_to(self.tool_window_keep(ctx, egui::Id::new(W_STRETCH)))
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(
                    "Where the part was stretched, the sculpt is stretched too. Re-bake keeps the stretched shape as it is. Retarget plays the brush strokes again on the new size.",
                );
                let r = crate::theme::paint::slider(ui,
                    egui::Slider::new(&mut self.sculpt.threshold, 1.01..=3.0)
                        .text("Stretch limit")
                        .fixed_decimals(2),
                );
                tipped(r, "Stretch limit", "Stretch limit");
                match &areas {
                    None => {
                        ui.label("Nothing is stretched yet. Change a size of the part and look here.");
                    }
                    Some(a) => {
                        let total: usize = a.iter().map(|a| a.points).sum();
                        ui.label(
                            RichText::new(format!(
                                "{} area(s), {} point(s) above {:.2}",
                                a.len(),
                                total,
                                self.sculpt.threshold
                            ))
                            .strong(),
                        );
                        for (i, a) in a.iter().enumerate() {
                            let sel = self.sculpt.area == Some(i);
                            let text = format!(
                                "Area {}: {} points, up to {:.2}x, near ({:.0}, {:.0}, {:.0})",
                                i + 1,
                                a.points,
                                a.max_ratio,
                                a.centre[0],
                                a.centre[1],
                                a.centre[2]
                            );
                            let r = ui.selectable_label(sel, &text);
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::SelectableLabel,
                                    true,
                                    sel,
                                    format!("Stretched area {}", i + 1),
                                )
                            });
                            if r.clicked() {
                                pick = Some(i);
                            }
                        }
                    }
                }
                let area = self
                    .sculpt
                    .area
                    .and_then(|i| areas.as_ref().and_then(|a| a.get(i)).cloned());
                ui.horizontal(|ui| {
                    if button(ui, "Re-bake area", "Re-bake area", area.is_some())
                        && let Some(a) = &area
                    {
                        sends.push((
                            "sculpt.rebake",
                            json!({"point": a.centre, "radius": a.radius * 1.2 + 1.0}),
                        ));
                    }
                    if button(ui, "Re-bake all", "Re-bake all", true) {
                        sends.push(("sculpt.rebake", json!({})));
                    }
                });
                ui.horizontal(|ui| {
                    if button(ui, "Retarget area", "Retarget area", area.is_some())
                        && let Some(a) = &area
                    {
                        sends.push((
                            "sculpt.retarget",
                            json!({"point": a.centre, "radius": a.radius * 1.2 + 1.0}),
                        ));
                    }
                    if button(ui, "Retarget all", "Retarget all", true) {
                        sends.push(("sculpt.retarget", json!({})));
                    }
                });
                ui.separator();
                ui.label("A stretched skin gets coarse. A finer skin has more points; the layers are carried over by position.");
                ui.horizontal(|ui| {
                    ui.label("Resolution");
                    let t = &mut self.sculpt.remesh_to;
                    text_edit(ui, t, "Remesh resolution", 50.0);
                    if button(ui, "Remesh", "Remesh", true) {
                        match self.sculpt.remesh_to.trim().parse::<u32>() {
                            Ok(n) if (1..=96).contains(&n) => {
                                sends.push(("sculpt.remesh", json!({"resolution": n})));
                            }
                            _ => remesh_bad = true,
                        }
                    }
                });
                error_line(ui, self.sculpt.errors.get(&Where::Stretch));
            });
        if pick.is_some() {
            self.sculpt.area = pick;
        }
        if remesh_bad {
            self.sculpt.errors.insert(
                Where::Stretch,
                "Resolution: type a whole number from 1 to 96.".to_owned(),
            );
        }
        for (n, a) in sends {
            self.sculpt_send(n, a, Where::Stretch);
        }
    }

    fn sculpt_loose_window(&mut self, ctx: &egui::Context) {
        if !self.sculpt.loose_open {
            return;
        }
        let mut sends: Vec<(&'static str, Value)> = Vec::new();
        let mut pick: Option<usize> = None;
        let spot_bottom = self.sculpt_corners().2;
        egui::Window::new("Loose anchors")
            .id(egui::Id::new(W_LOOSE))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .default_pos(spot_bottom)
            // (inside the view when it has room: not over the ribbon or the status bar)
            .constrain_to(self.tool_window_keep(ctx, egui::Id::new(W_LOOSE)))
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(
                    "A loose anchor is a bump or dent whose place on the part is gone, for example because a face was removed. It is not part of the shape until you move it onto the nearest place that is left, or delete it.",
                );
                let loose = self.sculpt.loose.clone();
                if loose.is_empty() {
                    ui.label("No loose anchors.");
                } else {
                    ui.label(RichText::new(format!("{} loose anchor(s)", loose.len())).strong());
                }
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    for (i, l) in loose.iter().enumerate() {
                        let sel = self.sculpt.loose_pick == Some(i);
                        let r = ui.selectable_label(
                            sel,
                            format!(
                                "Layer {}: anchor {}, {}, {}",
                                l.layer, l.anchor[0], l.anchor[1], l.anchor[2]
                            ),
                        );
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                sel,
                                format!("Loose anchor {}", i + 1),
                            )
                        });
                        if r.clicked() {
                            pick = Some(i);
                        }
                    }
                });
                let one = self
                    .sculpt
                    .loose_pick
                    .and_then(|i| self.sculpt.loose.get(i).cloned());
                ui.horizontal(|ui| {
                    if button(ui, "Reattach", "Reattach", one.is_some())
                        && let Some(l) = &one
                    {
                        sends.push((
                            "sculpt.loose_reattach",
                            json!({"layer": l.layer, "anchor": l.anchor}),
                        ));
                    }
                    if button(ui, "Reattach all", "Reattach all", !loose.is_empty()) {
                        sends.push(("sculpt.loose_reattach", json!({})));
                    }
                    if button(ui, "Delete anchors", "Delete anchors", !loose.is_empty()) {
                        sends.push(("sculpt.loose_delete", json!({})));
                    }
                });
                error_line(ui, self.sculpt.errors.get(&Where::Loose));
            });
        if pick.is_some() {
            self.sculpt.loose_pick = pick;
        }
        for (n, a) in sends {
            self.sculpt_send(n, a, Where::Loose);
        }
    }

    fn sculpt_frame_window(&mut self, ctx: &egui::Context) {
        if !self.sculpt.frame_open {
            return;
        }
        let mut go = false;
        let mut load = false;
        let spot_top = self.sculpt_corners().1;
        egui::Window::new("Resize frame")
            .id(egui::Id::new(W_FRAME))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::RIGHT_TOP)
            .default_pos(spot_top)
            // (inside the view when it has room: not over the ribbon or the status bar)
            .constrain_to(self.tool_window_keep(ctx, egui::Id::new(W_FRAME)))
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                let Some(sc) = self.sculpt.sculpt().cloned() else {
                    ui.label("There is no sculpt yet.");
                    return;
                };
                let keys: &[(&'static str, &str)] = match sc.shape() {
                    "box" => &[
                        ("width", "Width (X)"),
                        ("depth", "Depth (Y)"),
                        ("height", "Height (Z)"),
                    ],
                    "cylinder" => &[("radius", "Radius"), ("height", "Height (Z)")],
                    "sphere" => &[("radius", "Radius")],
                    _ => &[],
                };
                if keys.is_empty() {
                    ui.label("This sculpt hangs on the faces of the part. Change the sizes of the part itself (Parameters), and the sculpt follows.");
                    return;
                }
                ui.label(format!(
                    "The frame of {} is a {}. Type the new sizes in millimetres.",
                    sc.name,
                    sc.shape()
                ));
                if self.sculpt.sizes.is_empty() {
                    load = true;
                }
                for (k, label) in keys {
                    ui.horizontal(|ui| {
                        ui.label(*label);
                        let t = self.sculpt.sizes.entry(k).or_default();
                        let r = text_edit(ui, t, label, 100.0);
                        tipped(r, "Frame size", label);
                    });
                }
                if let Some((max, above, total)) = self.sculpt.last_stretch {
                    ui.label(format!(
                        "Last change: stretched up to {max:.2}x, {above} of {total} points above the limit"
                    ));
                }
                error_line(ui, self.sculpt.errors.get(&Where::Frame));
                if button(ui, "Apply sizes", "Apply sizes", true) {
                    go = true;
                }
            });
        if load && let Some(sc) = self.sculpt.sculpt().cloned() {
            for k in ["width", "depth", "height", "radius"] {
                if let Some(x) = sc.frame[k].as_f64() {
                    self.sculpt.sizes.insert(k, crate::sheetui::nice(x));
                }
            }
        }
        if go && let Some(sc) = self.sculpt.sculpt().cloned() {
            let mut args = json!({"threshold": f64::from(self.sculpt.threshold)});
            let mut bad = None;
            for (k, v) in self.sculpt.sizes.clone() {
                if sc.frame[k].is_null() {
                    continue;
                }
                match parse_number(&v) {
                    Some(x) => args[k] = json!(x),
                    None => {
                        bad = Some(format!("{k}: type a number, for example 80."));
                    }
                }
            }
            match bad {
                Some(e) => {
                    self.sculpt.errors.insert(Where::Frame, e);
                }
                None => self.sculpt_send("sculpt.resize_frame", args, Where::Frame),
            }
        }
    }

    fn sculpt_health_window(&mut self, ctx: &egui::Context) {
        if !self.sculpt.health_open {
            return;
        }
        let mut run = false;
        let mut export: Option<crate::files::Purpose> = None;
        let spot_bottom = self.sculpt_corners().2;
        egui::Window::new("Health & Export")
            .id(egui::Id::new(W_HEALTH))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .default_pos(spot_bottom)
            // (inside the view when it has room: not over the ribbon or the status bar)
            .constrain_to(self.tool_window_keep(ctx, egui::Id::new(W_HEALTH)))
            .show(ctx, |ui| {
                ui.set_min_width(420.0);
                if self.sculpt.sculpt().is_none() {
                    ui.label("There is no sculpt yet.");
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label("Wall limit (mm)");
                    let t = &mut self.sculpt.min_wall;
                    text_edit(ui, t, "Wall limit", 60.0);
                    ui.label("Overhang limit (degrees)");
                    let t = &mut self.sculpt.overhang_angle;
                    text_edit(ui, t, "Overhang limit", 60.0);
                });
                if button(ui, "Run check", "Run check", true) {
                    run = true;
                }
                if let Some(h) = &self.sculpt.health {
                    health_table(ui, h);
                }
                check(
                    ui,
                    &mut self.sculpt.show_thin,
                    "Show thin walls in the view",
                    "Show thin walls",
                );
                check(
                    ui,
                    &mut self.sculpt.show_overhangs,
                    "Show overhangs in the view",
                    "Show overhangs",
                );
                if (self.sculpt.show_thin || self.sculpt.show_overhangs)
                    && let Some(view) = self.sculpt.current.as_ref().and_then(|n| {
                        self.docs
                            .get(self.active)?
                            .sculpts
                            .iter()
                            .find(|s| &s.name == n)
                    })
                    && !self.sculpt.health_is_fresh(view)
                {
                    ui.label(
                        RichText::new("Run the check to colour the triangles (the shape has changed or was not checked).")
                            .weak(),
                    );
                }
                error_line(ui, self.sculpt.errors.get(&Where::Health));
                ui.separator();
                ui.label("Write the shape to a file for printing or for another program:");
                ui.horizontal(|ui| {
                    for (label, p) in [
                        ("Export STL", crate::files::Purpose::ExportStl),
                        ("Export 3MF", crate::files::Purpose::Export3mf),
                        ("Export OBJ", crate::files::Purpose::ExportObj),
                        ("Export GLB", crate::files::Purpose::ExportGlb),
                    ] {
                        if button(ui, label, label, true) {
                            export = Some(p);
                        }
                    }
                });
                if let Some(path) = &self.sculpt.exported {
                    ui.label(RichText::new(format!("Wrote {path}")).weak());
                }
            });
        if run {
            let mut args = json!({});
            let wall = parse_number(&self.sculpt.min_wall);
            let angle = parse_number(&self.sculpt.overhang_angle);
            match (wall, angle) {
                (Some(w), Some(a)) => {
                    args["min_wall"] = json!(w);
                    args["max_overhang_angle"] = json!(a);
                    self.sculpt_send("sculpt.health", args, Where::Health);
                }
                _ => {
                    self.sculpt.errors.insert(
                        Where::Health,
                        "The limits must be numbers, for example 1.2 and 45.".to_owned(),
                    );
                }
            }
        }
        if let Some(p) = export {
            self.sculpt.exported = None;
            self.ask_file(p);
        }
    }
}

/// The table of what `sculpt.health` answered.
fn health_table(ui: &mut egui::Ui, h: &Value) {
    let yes = |b: &Value| {
        if b.as_bool().unwrap_or(false) {
            "yes"
        } else {
            "no"
        }
    };
    let hh = &h["health"];
    let wall = &h["wall_thickness"];
    let over = &h["overhang"];
    let rows: Vec<(&str, String)> = vec![
        ("Fit to print", yes(&h["printable"]).to_owned()),
        ("Watertight", yes(&hh["watertight"]).to_owned()),
        (
            "Consistent winding",
            yes(&hh["consistent_winding"]).to_owned(),
        ),
        (
            "Self-crossings",
            hh["self_intersections"].as_u64().unwrap_or(0).to_string(),
        ),
        (
            "Separate shells",
            hh["shells"].as_u64().unwrap_or(0).to_string(),
        ),
        (
            "Volume (mm3)",
            crate::sheetui::nice(hh["volume"].as_f64().unwrap_or(0.0)),
        ),
        (
            "Surface (mm2)",
            crate::sheetui::nice(hh["area"].as_f64().unwrap_or(0.0)),
        ),
        (
            "Thinnest wall (mm)",
            match wall["min"].as_f64() {
                Some(m) => format!(
                    "{} ({} triangle(s) thinner than {})",
                    crate::sheetui::nice(m),
                    wall["thin_triangles"].as_u64().unwrap_or(0),
                    crate::sheetui::nice(wall["limit"].as_f64().unwrap_or(0.0))
                ),
                None => "not checked (too many triangles)".to_owned(),
            },
        ),
        (
            "Overhangs",
            format!(
                "{} triangle(s), {} mm2 need support",
                over["triangles"].as_u64().unwrap_or(0),
                crate::sheetui::nice(over["area"].as_f64().unwrap_or(0.0))
            ),
        ),
    ];
    egui::Grid::new("sculpt_health_table")
        .striped(true)
        .num_columns(2)
        .show(ui, |ui| {
            for (k, v) in rows {
                ui.label(k);
                ui.label(v);
                ui.end_row();
            }
        });
    if let Some(w) = h["warnings"].as_array() {
        for w in w.iter().filter_map(Value::as_str) {
            ui.label(RichText::new(w).weak());
        }
    }
}

impl SculptUi {
    pub fn set_brush(&mut self, b: Option<Brush>) {
        self.brush = b;
    }
}

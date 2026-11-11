//! A drawing in the window: the sheet as it will print, panned and zoomed, with the sheets, the
//! title block's words, the views and the notes beside it. Every change is a command on the
//! session (`drawing.add_view`, `drawing.set_view` …), the commands an agent gives.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, WidgetInfo,
    WidgetType, pos2, vec2,
};
use serde_json::{Value, json};
use sf_bridge::{DrawingInfo, Item, Pen};

use crate::shell::Shell;
use crate::sketchedit::{Cam2, V2};

/// A straight edge of a view, picked with the pointer: the view, and its two ends in sheet
/// millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetEdge {
    pub doc: usize,
    pub view: i64,
    pub a: V2,
    pub b: V2,
}

/// Lines thinner than this on a sheet are dimensions and the like, not the edges of a part.
const EDGE_MIN_WIDTH: f64 = 0.3;

/// How far below the top of a laid-out line its baseline is.
fn baseline_of(galley: &egui::Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|r| r.glyphs.first().map(|g| r.pos.y + g.pos.y))
        .unwrap_or(galley.size().y * 0.8)
}

/// The top left corner of a line of text whose baseline is to start (`left`), end (`right`) or be
/// centred (`centre`) at `anchor`.
pub fn text_top_left(anchor: Pos2, width: f32, baseline: f32, align: &str) -> Pos2 {
    let x = match align {
        "centre" | "center" => anchor.x - width / 2.0,
        "right" => anchor.x - width,
        _ => anchor.x,
    };
    Pos2::new(x, anchor.y - baseline)
}

/// The straight piece of a view's drawn edges nearest to a place on the sheet, within `reach`
/// millimetres. Only lines inside the view's own box count, so the title block, the frame and the
/// dimension lines are never picked.
pub fn pick_edge(
    items: &[Item],
    view: &sf_bridge::ViewInfo,
    p: V2,
    reach: f64,
) -> Option<(V2, V2)> {
    let size = view.size?;
    let (hx, hy) = (size[0] / 2.0 + 0.5, size[1] / 2.0 + 0.5);
    let inside = |q: (f64, f64)| (q.0 - view.at[0]).abs() <= hx && (q.1 - view.at[1]).abs() <= hy;
    let mut best: Option<(f64, (V2, V2))> = None;
    let mut consider = |a: (f64, f64), b: (f64, f64)| {
        if !(inside(a) && inside(b)) || (a.0 - b.0).hypot(a.1 - b.1) < 1e-9 {
            return;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((p[0] - a.0) * dx + (p[1] - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        let d = (p[0] - (a.0 + t * dx)).hypot(p[1] - (a.1 + t * dy));
        if d <= reach && best.is_none_or(|(e, _)| d < e) {
            best = Some((d, ([a.0, a.1], [b.0, b.1])));
        }
    };
    for item in items {
        match item {
            Item::Line { a, b, pen } if pen.width >= EDGE_MIN_WIDTH => consider(*a, *b),
            Item::Path { points, pen, .. } if pen.width >= EDGE_MIN_WIDTH => {
                for w in points.windows(2) {
                    consider(w[0], w[1]);
                }
            }
            _ => {}
        }
    }
    best.map(|(_, e)| e)
}

/// What is picked in the list of a drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetPick {
    View(i64),
    Note(i64),
}

/// `#rrggbb` as a colour; black if it is not one.
fn colour(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    if h.len() == 6
        && let Ok(n) = u32::from_str_radix(h, 16)
    {
        return Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
    }
    Color32::BLACK
}

/// A drawing's things to draw, painted on the screen. `at` turns a point of the sheet
/// (millimetres, y up) into a point of the screen; `scale` is points to a millimetre.
pub fn paint_items(painter: &egui::Painter, items: &[Item], at: &dyn Fn(V2) -> Pos2, scale: f64) {
    let stroke =
        |pen: &Pen| Stroke::new(((pen.width * scale) as f32).max(1.0), colour(&pen.colour));
    let pts = |l: &[(f64, f64)]| -> Vec<Pos2> { l.iter().map(|p| at([p.0, p.1])).collect() };
    let line = |painter: &egui::Painter, points: Vec<Pos2>, pen: &Pen| {
        if pen.dash.is_empty() {
            painter.add(Shape::line(points, stroke(pen)));
        } else {
            let w = (pen.width * scale).max(1.0) as f32;
            let (on, off) = (
                pen.dash.first().copied().unwrap_or(3.0) as f32 * w,
                pen.dash.get(1).copied().unwrap_or(2.0) as f32 * w,
            );
            painter.extend(Shape::dashed_line(
                &points,
                stroke(pen),
                on.max(2.0),
                off.max(2.0),
            ));
        }
    };
    for item in items {
        match item {
            Item::FillRect { a, b, colour: c } => {
                painter.rect_filled(
                    Rect::from_two_pos(at([a.0, a.1]), at([b.0, b.1])),
                    0.0,
                    colour(c),
                );
            }
            Item::Rect { a, b, pen, brush } => {
                let r = Rect::from_two_pos(at([a.0, a.1]), at([b.0, b.1]));
                if let Some(c) = brush {
                    painter.rect_filled(r, 0.0, colour(c));
                }
                painter.rect_stroke(r, 0.0, stroke(pen), egui::StrokeKind::Middle);
            }
            Item::Line { a, b, pen } => line(painter, vec![at([a.0, a.1]), at([b.0, b.1])], pen),
            Item::Path { points, pen, .. } => line(painter, pts(points), pen),
            Item::Polygon { points, pen, brush } => {
                let mut p = pts(points);
                if let Some(c) = brush {
                    painter.add(Shape::convex_polygon(p.clone(), colour(c), Stroke::NONE));
                }
                if let Some(first) = p.first().copied() {
                    p.push(first);
                }
                line(painter, p, pen);
            }
            Item::FillPath {
                loops, colour: c, ..
            } => {
                // (the outlines; a hole in a fill is not worked out here)
                for l in loops {
                    painter.add(Shape::line(pts(l), Stroke::new(1.0, colour(c))));
                }
            }
            Item::Ellipse {
                centre,
                rx,
                ry,
                pen,
                brush,
            } => {
                let c = at([centre.0, centre.1]);
                let (rx, ry) = ((rx * scale) as f32, (ry * scale) as f32);
                let ring: Vec<Pos2> = (0..=64)
                    .map(|k| {
                        let a = std::f32::consts::TAU * k as f32 / 64.0;
                        pos2(c.x + rx * a.cos(), c.y + ry * a.sin())
                    })
                    .collect();
                if let Some(b) = brush {
                    painter.add(Shape::convex_polygon(ring.clone(), colour(b), Stroke::NONE));
                }
                painter.add(Shape::line(ring, stroke(pen)));
            }
            Item::Text {
                text,
                at: p,
                height,
                bold,
                align,
                colour: c,
            } => {
                let size = (sf_bridge::font_size(*height) * scale) as f32;
                if size < 2.0 {
                    continue;
                }
                // (one face for bold and plain: the sheet's own lettering is the font of the printout)
                let _ = bold;
                let font = FontId::proportional(size);
                // The sheet gives the baseline of the words. Anchored by the bottom of the line
                // they would stand on its descent, higher than the sheet says: a part number
                // then climbed into the label over it.
                let galley = painter.layout_no_wrap(text.clone(), font, colour(c));
                let anchor = at([p.0, p.1]);
                let top_left = text_top_left(
                    anchor,
                    galley.size().x,
                    baseline_of(&galley),
                    align.as_str(),
                );
                painter.galley(top_left, galley, colour(c));
            }
        }
    }
}

impl Shell {
    /// Whether the document in front is a drawing the session holds.
    pub fn drawing_in_front(&self) -> bool {
        !self.home
            && self.live.is_some()
            && self.docs.get(self.active).is_some_and(|d| {
                d.session && d.session_kind == Some(sf_core::model::DocKind::Drawing)
            })
    }

    /// The drawing to show: the one a view or note being made would leave, else the drawing.
    fn shown_drawing(&self, i: usize) -> Option<&DrawingInfo> {
        let d = self.docs.get(i)?;
        d.drawing_preview.as_ref().or(d.drawing.as_ref())
    }

    /// Give the session a command on the drawing in front.
    pub fn drawing_command(&mut self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
            self.status = format!("{name}...");
        }
    }

    /// The sheet, in place of the 3D view.
    pub fn drawing_canvas(&mut self, ui: &mut egui::Ui, i: usize, reserve: f32) {
        let mut avail = ui.available_size();
        avail.y = (avail.y - reserve).max(60.0);
        let (rect, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, "Drawing sheet"));
        if resp.clicked() || resp.drag_started() {
            self.active = i;
        }
        let Some(info) = self.shown_drawing(i).cloned() else {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Reading the drawing...",
                FontId::proportional(14.0),
                Color32::GRAY,
            );
            return;
        };
        let size = (f64::from(rect.width()), f64::from(rect.height()));
        // see the whole sheet first, and again when it changes size
        let fit_key = (info.width.to_bits(), info.height.to_bits());
        let fitted = self.sheet_fit.get(&i) == Some(&fit_key);
        if !fitted {
            self.sheet_cam
                .insert(i, Cam2::fit([0.0, 0.0], [info.width, info.height], size));
            self.sheet_fit.insert(i, fit_key);
        }
        let mut cam = self.sheet_cam.get(&i).copied().unwrap_or(Cam2 {
            centre: [0.0, 0.0],
            scale: 1.0,
        });
        // wheel: zoom about the pointer; middle or right button: pan
        if let Some(p) = resp.hover_pos() {
            let scroll = ui.input(|inp| inp.smooth_scroll_delta.y);
            if scroll != 0.0 {
                cam.zoom(
                    (f64::from(scroll) * 0.0015).exp(),
                    (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)),
                    size,
                );
            }
        }
        // a table picked up with the pointer is carried, not the sheet
        let tables = info.sheet().map(|s| s.tables.clone()).unwrap_or_default();
        let before = cam;
        let carrying = self.table_drag(ui, &resp, &tables, &|p: Pos2| {
            before.to_world(
                (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)),
                size,
            )
        });
        let carrying = carrying
            || self.view_drag(ui, &resp, i, &|p: Pos2| {
                before.to_world(
                    (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)),
                    size,
                )
            });
        if !carrying
            && (resp.dragged_by(egui::PointerButton::Middle)
                || resp.dragged_by(egui::PointerButton::Secondary)
                || resp.dragged_by(egui::PointerButton::Primary))
        {
            let d = resp.drag_delta();
            cam.pan(f64::from(d.x), f64::from(d.y));
        }
        self.sheet_cam.insert(i, cam);
        let at = |p: V2| {
            let (x, y) = cam.to_screen(p, size);
            pos2(rect.min.x + x as f32, rect.min.y + y as f32)
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            0.0,
            Color32::from_gray(if self.dark { 50 } else { 215 }),
        );
        let paper = Rect::from_two_pos(at([0.0, 0.0]), at([info.width, info.height]));
        painter.rect_filled(paper, 0.0, Color32::WHITE);
        paint_items(&painter, &info.items, &at, cam.scale);
        self.table_drag_paint(&painter, &at);
        self.view_drag_paint(&painter, &at);
        painter.rect_stroke(
            paper,
            0.0,
            Stroke::new(1.0, Color32::GRAY),
            egui::StrokeKind::Middle,
        );
        // a tool: a click at a place of the sheet, and the clicks so far shown
        let world = |p: Pos2| {
            cam.to_world(
                (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)),
                size,
            )
        };
        if self.sheet_tool.is_none()
            && resp.clicked_by(egui::PointerButton::Primary)
            && let Some(p) = resp.interact_pointer_pos()
        {
            let w = world(p);
            // (a few pixels of reach, whatever the zoom)
            let reach = 5.0 / cam.scale.max(1e-9);
            self.sheet_edge = self.view_at(i, w).cloned().and_then(|v| {
                let (a, b) = pick_edge(&info.items, &v, w, reach)?;
                Some(SheetEdge {
                    doc: i,
                    view: v.id,
                    a,
                    b,
                })
            });
            if let Some(e) = &self.sheet_edge {
                self.status = format!(
                    "Edge picked, {} mm: press Dimension to measure it",
                    crate::camui::plain_mm((e.b[0] - e.a[0]).hypot(e.b[1] - e.a[1]))
                );
            }
        }
        if let Some(e) = self
            .sheet_edge
            .filter(|e| e.doc == i && self.sheet_tool.is_none())
        {
            painter.line_segment(
                [at(e.a), at(e.b)],
                Stroke::new(3.0, Color32::from_rgb(240, 140, 20)),
            );
            for end in [e.a, e.b] {
                painter.circle_filled(at(end), 3.5, Color32::from_rgb(240, 140, 20));
            }
            // (also said to the screen reader, and to the tests, which cannot see colours)
            let label = format!(
                "Picked edge, {} mm",
                crate::camui::plain_mm((e.b[0] - e.a[0]).hypot(e.b[1] - e.a[1]))
            );
            let r = ui.interact(
                Rect::from_two_pos(at(e.a), at(e.b)).expand(2.0),
                ui.id().with("picked-edge"),
                Sense::hover(),
            );
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label.clone()));
        }
        if self.sheet_tool.is_some() {
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(p) = resp.interact_pointer_pos()
            {
                self.sheet_click(i, world(p));
            }
            // Enter ends a stack of dimensions
            if self
                .sheet_tool
                .as_deref()
                .is_some_and(crate::drawingmarkup::is_stack)
                && !ui.ctx().egui_wants_keyboard_input()
                && ui.input(|inp| inp.key_pressed(egui::Key::Enter))
            {
                self.markup_finish_stack(i);
            }
            let blue = Color32::from_rgb(40, 100, 200);
            let mids: Vec<Pos2> = self
                .sheet_clicks
                .iter()
                .filter_map(|(v, r)| {
                    let view = info.sheet()?.views.iter().find(|x| x.id == *v)?;
                    Some(at([view.at[0] + r[0], view.at[1] + r[1]]))
                })
                .collect();
            for (k, m) in mids.iter().enumerate() {
                painter.circle_filled(*m, 4.0, blue);
                if let Some(next) = mids.get(k + 1).copied().or(resp.hover_pos()) {
                    painter.line_segment([*m, next], Stroke::new(1.0, blue));
                }
            }
        }
        if let (Some(p), true) = (resp.hover_pos(), self.sheet_tool.is_some()) {
            let w = world(p);
            painter.text(
                p + vec2(12.0, -12.0),
                Align2::LEFT_BOTTOM,
                format!("{:.1}, {:.1}", w[0], w[1]),
                FontId::monospace(11.0),
                Color32::from_rgb(40, 100, 200),
            );
        }
    }

    /// The sheets, the title block, the views and the notes.
    pub fn drawing_panel_ui(&mut self, ui: &mut egui::Ui) {
        let a = self.active;
        let Some(info) = self.docs[a].drawing.clone() else {
            ui.label("Reading the drawing...");
            return;
        };
        ui.label(RichText::new(format!("Drawing: {}", self.docs[a].title)).strong());
        // how it generated
        let r = &info.report;
        if r.ok && r.stale.is_empty() {
            ui.label(RichText::new(r.message.clone()).weak());
        } else {
            let text = if r.ok {
                format!("Out of date: {}", r.stale.join(", "))
            } else {
                r.message.clone()
            };
            ui.colored_label(Color32::from_rgb(220, 140, 40), text);
            let b = ui.button("Update the views");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Update the views"));
            if b.clicked() {
                self.drawing_command("drawing.update", json!({}));
            }
        }
        let mut cmd: Option<(&'static str, Value)> = None;
        let mut pick: Option<SheetPick> = None;
        // the tool in use
        if let Some(tool) = self.sheet_tool.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Tool: {tool}")).strong());
                if tool == "Dimension" {
                    ui.checkbox(&mut self.sheet_aligned, "Straight between the points")
                        .widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::Checkbox,
                                true,
                                self.sheet_aligned,
                                "Straight between the points",
                            )
                        });
                }
                let stop = ui.button("Stop");
                stop.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Stop the tool"));
                if stop.clicked() {
                    self.sheet_tool = None;
                    self.sheet_clicks.clear();
                }
            });
            self.markup_tool_panel(ui, &tool, info.sheet());
        }
        // the sheets
        ui.add_space(4.0);
        ui.label(RichText::new("Sheets").weak());
        for s in &info.sheets {
            ui.horizontal(|ui| {
                let on = s.id == info.active_sheet;
                ui.label(format!(
                    "{}{}  {} {}",
                    if on { "▸ " } else { "  " },
                    s.name,
                    s.size,
                    s.orientation
                ));
                if info.sheets.len() > 1 {
                    let x = ui.small_button("x");
                    x.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, format!("Remove {}", s.name))
                    });
                    if x.clicked() {
                        cmd = Some(("drawing.remove_sheet", json!({"sheet": s.id})));
                    }
                }
            });
        }
        let add = ui.button("Add a sheet");
        add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add a sheet"));
        if add.clicked() {
            cmd = Some(("drawing.add_sheet", json!({})));
        }
        // the words of the title block
        ui.add_space(4.0);
        ui.label(RichText::new("Title block").weak());
        for (key, value) in &info.properties {
            ui.horizontal(|ui| {
                ui.label(key);
                let id = format!("{}|{key}", self.docs[a].id.clone().unwrap_or_default());
                let buf = self
                    .sheet_buf
                    .entry(id.clone())
                    .or_insert_with(|| value.clone());
                let t = ui.add(egui::TextEdit::singleline(buf).desired_width(130.0));
                t.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, format!("Title block {key}"))
                });
                if t.lost_focus() {
                    if buf != value
                        && ui.input(|inp| {
                            inp.key_pressed(egui::Key::Enter) || inp.key_pressed(egui::Key::Tab)
                        })
                    {
                        let mut args = serde_json::Map::new();
                        args.insert(key.to_lowercase(), json!(buf.trim()));
                        cmd = Some(("drawing.set_properties", Value::Object(args)));
                    }
                    self.sheet_buf.remove(&id);
                } else if !t.has_focus() && buf != value {
                    self.sheet_buf.remove(&id);
                }
            });
        }
        let Some(sheet) = info.sheet() else {
            return;
        };
        // the views
        ui.add_space(4.0);
        ui.label(RichText::new("Views").weak());
        if sheet.views.is_empty() {
            ui.label("None yet. Use Base View.");
        }
        for v in &sheet.views {
            ui.horizontal_wrapped(|ui| {
                let on = self.sheet_sel == Some(SheetPick::View(v.id));
                let mut text = RichText::new(format!("{} ({})", v.label, v.kind));
                if v.error.is_some() {
                    text = text.color(Color32::from_rgb(220, 70, 60));
                } else if v.stale {
                    text = text.color(Color32::from_rgb(220, 140, 40));
                }
                let r = ui.selectable_label(on, text);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, on, v.label.clone())
                });
                let r = match &v.error {
                    Some(e) => r.on_hover_text(e.as_str()),
                    None => r,
                };
                if r.clicked() {
                    pick = Some(SheetPick::View(v.id));
                }
                ui.label("Scale");
                let id = format!(
                    "view|{}|{}",
                    self.docs[a].id.clone().unwrap_or_default(),
                    v.id
                );
                let shown = crate::params::trim_number(v.scale);
                let buf = self
                    .sheet_buf
                    .entry(id.clone())
                    .or_insert_with(|| shown.clone());
                let t = ui.add(egui::TextEdit::singleline(buf).desired_width(44.0));
                t.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{} scale", v.label))
                });
                if t.lost_focus() {
                    if *buf != shown
                        && let Ok(n) = buf.trim().parse::<f64>()
                        && ui.input(|inp| {
                            inp.key_pressed(egui::Key::Enter) || inp.key_pressed(egui::Key::Tab)
                        })
                    {
                        cmd = Some(("drawing.set_view", json!({"view": v.id, "scale": n})));
                    }
                    self.sheet_buf.remove(&id);
                } else if !t.has_focus() && *buf != shown {
                    self.sheet_buf.remove(&id);
                }
                let mut hidden = v.display == "hidden";
                let h = ui.checkbox(&mut hidden, "Hidden lines");
                h.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        true,
                        v.display == "hidden",
                        format!("{} hidden lines", v.label),
                    )
                });
                if h.changed() {
                    cmd = Some((
                        "drawing.set_view",
                        json!({"view": v.id, "display": if hidden { "hidden" } else { "visible" }}),
                    ));
                }
                let x = ui.small_button("x");
                x.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, format!("Remove {}", v.label))
                });
                if x.clicked() {
                    cmd = Some((
                        "drawing.remove_view",
                        json!({"view": v.id, "children": true}),
                    ));
                }
            });
        }
        let std_button = ui.button("Standard views");
        std_button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Standard views"));
        if std_button.clicked() {
            self.run_command("Standard Views");
        }
        // the notes
        ui.add_space(4.0);
        ui.label(RichText::new("Dimensions and notes").weak());
        if sheet.notes.is_empty() {
            ui.label("None yet.");
        }
        for n in &sheet.notes {
            ui.horizontal(|ui| {
                let on = self.sheet_sel == Some(SheetPick::Note(n.id));
                let mut text = RichText::new(format!("{}: {}", n.kind, n.caption));
                if n.sick {
                    text = text.color(Color32::from_rgb(220, 70, 60));
                }
                let name = format!("{} {}", n.kind, n.caption);
                let r = ui.selectable_label(on, text);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, on, name.clone())
                });
                if r.clicked() {
                    pick = Some(SheetPick::Note(n.id));
                }
                let x = ui.small_button("x");
                x.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, format!("Remove {name}"))
                });
                if x.clicked() {
                    cmd = Some(("drawing.remove_annotation", json!({"id": n.id})));
                }
            });
        }
        if pick.is_some() {
            self.sheet_sel = pick;
        }
        self.markup_selection_ui(ui, sheet);
        self.markup_tables_ui(ui, sheet);
        if let Some((name, args)) = cmd {
            self.drawing_command(name, args);
        }
    }
}

/// What to tell the person about the next click of a tool of the sheet.
pub fn sheet_prompt(tool: &str, done: usize) -> &'static str {
    match (tool, done) {
        ("Dimension", 0) => {
            "Dimension: click the first point on a view (it jumps to a corner of the part)"
        }
        ("Dimension", _) => "Dimension: click the second point",
        ("Angular", 0) => "Angular: click a point on the first arm",
        ("Angular", 1) => "Angular: click the corner",
        ("Angular", _) => "Angular: click a point on the second arm",
        ("Radius", 0) => "Radius: click the middle of the circle",
        ("Radius", _) => "Radius: click a point on the circle",
        ("Diameter", 0) => "Diameter: click the middle of the circle",
        ("Diameter", _) => "Diameter: click a point on the circle",
        ("Note", _) => "Note: click where the note goes",
        _ if crate::drawingmarkup::is_tool(tool) => crate::drawingmarkup::prompt(tool, done),
        _ => "Click on a view",
    }
}

/// How many clicks a tool of the sheet takes.
fn clicks_needed(tool: &str) -> usize {
    match tool {
        "Angular" => 3,
        "Note" | "Centre Mark" => 1,
        t if crate::drawingsymbols::is_tool(t) => 1,
        // the points of a stack are as many as the person clicks: Enter ends it
        "Baseline" | "Chain" | "Ordinate" => usize::MAX,
        _ => 2,
    }
}

impl Shell {
    /// The view of the active sheet that a place on the sheet is on (with room for its label).
    pub fn view_at(&self, i: usize, p: V2) -> Option<&sf_bridge::ViewInfo> {
        let sheet = self.docs.get(i)?.drawing.as_ref()?.sheet()?;
        sheet
            .views
            .iter()
            .filter(|v| {
                v.size.is_some_and(|s| {
                    (p[0] - v.at[0]).abs() <= s[0] / 2.0 + 6.0
                        && (p[1] - v.at[1]).abs() <= s[1] / 2.0 + 6.0
                })
            })
            .min_by(|a, b| {
                let d = |v: &sf_bridge::ViewInfo| (p[0] - v.at[0]).hypot(p[1] - v.at[1]);
                d(a).total_cmp(&d(b))
            })
    }

    /// Dimension was pressed with an edge picked: the edge is measured, from one end to the other
    /// (along its axis for a level or upright edge, else straight), pinned to the corners.
    pub fn dimension_picked_edge(&mut self) {
        let Some(e) = self.sheet_edge.take() else {
            return;
        };
        let Some(view) = self
            .docs
            .get(e.doc)
            .and_then(|d| d.drawing.as_ref())
            .and_then(|d| d.sheet()?.views.iter().find(|v| v.id == e.view))
            .cloned()
        else {
            return;
        };
        let rel = |q: V2| [q[0] - view.at[0], q[1] - view.at[1]];
        let level = (e.a[1] - e.b[1]).abs() < 1e-6 || (e.a[0] - e.b[0]).abs() < 1e-6;
        let kind = if level && !self.sheet_aligned {
            "linear"
        } else {
            "aligned"
        };
        let mut args = json!({"view": view.id, "kind": kind,
            "points": [{"at": rel(e.a)}, {"at": rel(e.b)}]});
        if let Err(m) = self.markup.tol.put(&mut args, false) {
            self.status = format!("Dimension: {m}");
            return;
        }
        self.status = format!("Dimension of the edge of {}", view.label);
        self.drawing_command("drawing.add_dimension", args);
    }

    /// A click of a tool of the sheet at a place on the sheet.
    pub fn sheet_click(&mut self, i: usize, p: V2) {
        let Some(tool) = self.sheet_tool.clone() else {
            return;
        };
        // the hole table is placed anywhere on the sheet
        if tool == "Hole Table" {
            self.hole_table_click(i, p);
            return;
        }
        // the text of a hole note may sit outside the view, away from the hole
        let held = self
            .sheet_clicks
            .first()
            .filter(|_| tool == "Hole Note")
            .map(|(v, _)| *v);
        let found = match held {
            Some(id) => self
                .docs
                .get(i)
                .and_then(|d| d.drawing.as_ref())
                .and_then(|d| d.sheet()?.views.iter().find(|v| v.id == id)),
            None => self.view_at(i, p),
        };
        let Some(view) = found.cloned() else {
            self.status = format!("{tool}: click on a view");
            return;
        };
        if let Some((first, _)) = self.sheet_clicks.first()
            && *first != view.id
        {
            self.status = format!("{tool}: all the points are on one view ({})", view.label);
            return;
        }
        // (from the middle of the view, in sheet millimetres: the session finds the corner)
        let rel = [p[0] - view.at[0], p[1] - view.at[1]];
        self.sheet_clicks.push((view.id, rel));
        if self.sheet_clicks.len() < clicks_needed(&tool) {
            self.status = sheet_prompt(&tool, self.sheet_clicks.len()).into();
            return;
        }
        let points: Vec<V2> = self.sheet_clicks.drain(..).map(|(_, r)| r).collect();
        match tool.as_str() {
            "Note" => {
                self.note_edit = Some((view.id, points[0], String::new()));
            }
            t if crate::drawingmarkup::is_tool(t) => self.markup_tool_done(t, view.id, &points),
            _ => {
                let kind = match tool.as_str() {
                    "Angular" => "angular",
                    "Radius" => "radius",
                    "Diameter" => "diameter",
                    _ if self.sheet_aligned => "aligned",
                    _ => "linear",
                };
                let spec: Vec<Value> = points.iter().map(|q| json!({"at": q})).collect();
                let mut args = json!({"view": view.id, "kind": kind, "points": spec});
                // a tolerance and a fit, when the panel has them (not for an angle)
                if kind != "angular"
                    && let Err(e) = self.markup.tol.put(&mut args, false)
                {
                    self.status = format!("{tool}: {e}");
                    return;
                }
                self.drawing_command("drawing.add_dimension", args);
            }
        }
    }

    /// The window that takes the words of a note.
    pub fn note_ui(&mut self, ctx: &egui::Context) {
        let Some((view, at, mut text)) = self.note_edit.clone() else {
            return;
        };
        let mut done = false;
        let mut cancel = false;
        egui::Window::new("Note")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("What does the note say?");
                let t = ui.add(egui::TextEdit::singleline(&mut text).desired_width(240.0));
                t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Note text"));
                if !t.has_focus() && !t.lost_focus() {
                    t.request_focus();
                }
                if t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = true;
                }
                ui.horizontal(|ui| {
                    let can = !text.trim().is_empty();
                    let ok = ui.add_enabled(can, egui::Button::new("OK"));
                    ok.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add the note"));
                    if crate::tips::on(ok, "dialog:OK", "OK", None).clicked() {
                        done = true;
                    }
                    let c = ui.button("Cancel");
                    c.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Cancel the note")
                    });
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        if done && !text.trim().is_empty() {
            self.note_edit = None;
            self.drawing_command(
                "drawing.add_note",
                json!({"view": view, "kind": "note", "at": at, "text": text.trim()}),
            );
        } else if cancel {
            self.note_edit = None;
        } else {
            self.note_edit = Some((view, at, text));
        }
    }
}

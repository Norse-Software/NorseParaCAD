//! A cutting sheet in the window: the stock, the parts laid on it as outlines, and the path the
//! tool takes round them. Parts are picked and dragged on the sheet; the size of the stock and the
//! tool are set in windows; laying the parts out again is one button. Every change is a command on
//! the session (`cam.move_part`, `cam.set_sheet` …), the commands an agent gives.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, RichText, Sense, Shape, Stroke, WidgetInfo, WidgetType,
    pos2, vec2,
};
use serde_json::{Value, json};
use sf_cam::commands::PicturePart;

use crate::shell::Shell;
use crate::sketchedit::{Cam2, V2};

/// Whether a place is inside a closed run of points (a ray crossing the sides).
pub fn inside(points: &[[f64; 2]], p: V2) -> bool {
    let mut crossings = 0;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x > p[0] {
                crossings += 1;
            }
        }
    }
    crossings % 2 == 1
}

/// A part being dragged on the sheet.
pub struct CamDrag {
    pub part: i64,
    /// Where the pointer took hold, on the sheet, and where the part was then.
    pub from: V2,
    pub start: V2,
    /// Where it would go now.
    pub to: V2,
}

impl Shell {
    /// Whether the document in front is a cutting sheet the session holds.
    pub fn cam_in_front(&self) -> bool {
        !self.home
            && self.live.is_some()
            && self
                .docs
                .get(self.active)
                .is_some_and(|d| d.session && d.session_kind == Some(sf_core::model::DocKind::Cam))
    }

    /// Give the session a command on the sheet in front.
    pub fn cam_command(&mut self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
            self.status = format!("{name}...");
        }
    }

    /// The part under a place on the sheet.
    pub fn cam_part_at(&self, i: usize, p: V2) -> Option<&PicturePart> {
        let pic = self.docs.get(i)?.cam.as_ref()?;
        pic.parts
            .iter()
            .find(|part| part.loops.iter().any(|l| l.outer && inside(&l.points, p)))
    }

    /// The sheet, in place of the 3D view.
    pub fn cam_canvas(&mut self, ui: &mut egui::Ui, i: usize, reserve: f32) {
        let mut avail = ui.available_size();
        avail.y = (avail.y - reserve).max(60.0);
        let (rect, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, "Cutting sheet"));
        if resp.clicked() || resp.drag_started() {
            self.active = i;
        }
        let Some(pic) = self.docs[i]
            .cam_preview
            .clone()
            .or_else(|| self.docs[i].cam.clone())
        else {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Reading the sheet...",
                FontId::proportional(14.0),
                Color32::GRAY,
            );
            return;
        };
        let size = (f64::from(rect.width()), f64::from(rect.height()));
        let key = (pic.width.to_bits(), pic.height.to_bits());
        if self.sheet_fit.get(&i) != Some(&key) {
            self.sheet_cam
                .insert(i, Cam2::fit([0.0, 0.0], [pic.width, pic.height], size));
            self.sheet_fit.insert(i, key);
        }
        let mut cam = self.sheet_cam.get(&i).copied().unwrap_or(Cam2 {
            centre: [0.0, 0.0],
            scale: 1.0,
        });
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
        let world = |cam: &Cam2, p: Pos2| {
            cam.to_world(
                (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)),
                size,
            )
        };
        // a part is picked up with the left button; the rest of the sheet moves with the middle or
        // right one
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|inp| inp.pointer.press_origin())
        {
            let w = world(&cam, p);
            if let Some((id, position)) = self.cam_part_at(i, w).map(|p| (p.id, p.position)) {
                self.cam_drag = Some(CamDrag {
                    part: id,
                    from: w,
                    start: position,
                    to: position,
                });
                self.cam_sel = Some(id);
            }
        }
        if let (Some(d), true) = (
            &mut self.cam_drag,
            resp.dragged_by(egui::PointerButton::Primary),
        ) && let Some(p) = resp.interact_pointer_pos()
        {
            let w = world(&cam, p);
            d.to = [d.start[0] + w[0] - d.from[0], d.start[1] + w[1] - d.from[1]];
        }
        if resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (resp.dragged_by(egui::PointerButton::Primary) && self.cam_drag.is_none())
        {
            let d = resp.drag_delta();
            cam.pan(f64::from(d.x), f64::from(d.y));
        }
        if resp.drag_stopped()
            && let Some(d) = self.cam_drag.take()
            && d.to != d.start
        {
            self.cam_command(
                "cam.move_part",
                json!({"part": d.part, "position": [d.to[0], d.to[1]]}),
            );
        }
        if resp.clicked_by(egui::PointerButton::Primary)
            && let Some(p) = resp.interact_pointer_pos()
        {
            self.cam_sel = self.cam_part_at(i, world(&cam, p)).map(|part| part.id);
        }
        self.sheet_cam.insert(i, cam);
        let at = |p: V2| {
            let (x, y) = cam.to_screen(p, size);
            pos2(rect.min.x + x as f32, rect.min.y + y as f32)
        };
        let painter = ui.painter_at(rect);
        let t = crate::theme::tokens_of(ui);
        painter.rect_filled(rect, 0.0, t.raised);
        // the stock, and the margin the clamps keep
        let stock = egui::Rect::from_two_pos(at([0.0, 0.0]), at([pic.width, pic.height]));
        painter.rect_filled(stock, 0.0, Color32::from_rgb(196, 202, 210));
        painter.rect_stroke(
            stock,
            0.0,
            Stroke::new(1.5, t.border_strong),
            egui::StrokeKind::Middle,
        );
        if pic.margin > 0.0 {
            let m = egui::Rect::from_two_pos(
                at([pic.margin, pic.margin]),
                at([pic.width - pic.margin, pic.height - pic.margin]),
            );
            painter.extend(Shape::dashed_line(
                &[
                    m.left_top(),
                    m.right_top(),
                    m.right_bottom(),
                    m.left_bottom(),
                    m.left_top(),
                ],
                Stroke::new(1.0, t.danger),
                6.0,
                4.0,
            ));
        }
        let scale = cam.scale as f32;
        for part in &pic.parts {
            // a part being dragged is drawn where the pointer has it
            let shift = match &self.cam_drag {
                Some(d) if d.part == part.id => [d.to[0] - d.start[0], d.to[1] - d.start[1]],
                _ => [0.0, 0.0],
            };
            let picked = self.cam_sel == Some(part.id);
            for l in &part.loops {
                let pts: Vec<Pos2> = l
                    .points
                    .iter()
                    .map(|q| at([q[0] + shift[0], q[1] + shift[1]]))
                    .collect();
                if l.outer && !part.suppressed {
                    let mut ring = pts.clone();
                    // (a part is shaded over its outline; a hole in it shows the stock again)
                    if pts.len() > 2 && is_convex(&l.points) {
                        painter.add(Shape::convex_polygon(
                            std::mem::take(&mut ring),
                            t.info.gamma_multiply(0.45),
                            Stroke::NONE,
                        ));
                    }
                }
                let colour = if part.suppressed {
                    t.text_disabled
                } else if picked {
                    t.accent
                } else {
                    t.info
                };
                painter.add(Shape::line(
                    pts,
                    Stroke::new(if picked { 2.5 } else { 1.5 }, colour),
                ));
            }
            if let Some(first) = part
                .loops
                .iter()
                .find(|l| l.outer)
                .and_then(|l| l.points.first())
            {
                painter.text(
                    at([first[0] + shift[0], first[1] + shift[1]]) + vec2(4.0, -4.0),
                    Align2::LEFT_BOTTOM,
                    &part.name,
                    FontId::proportional(11.0),
                    Color32::BLACK,
                );
            }
        }
        // the tool's path, in the order it cuts
        if self.show_toolpath {
            for c in &pic.cuts {
                let colour = if c.ok { t.accent } else { t.danger };
                for line in &c.lines {
                    let pts: Vec<Pos2> = line.iter().map(|q| at(*q)).collect();
                    painter.add(Shape::line(
                        pts,
                        Stroke::new(1.2_f32.max(pic.tool_diameter as f32 * scale * 0.1), colour),
                    ));
                }
                if let Some(first) = c.lines.first().and_then(|l| l.first()) {
                    painter.text(
                        at(*first),
                        Align2::CENTER_CENTER,
                        c.order.to_string(),
                        FontId::proportional(10.0),
                        Color32::BLACK,
                    );
                }
            }
        }
    }

    /// The stock, the tool, the parts and the cuts.
    pub fn cam_panel_ui(&mut self, ui: &mut egui::Ui) {
        let a = self.active;
        let Some(pic) = self.docs[a].cam.clone() else {
            crate::theme::panel::empty(ui, "Reading the sheet...");
            return;
        };
        crate::theme::panel::title(ui, format!("Cutting sheet: {}", self.docs[a].title));
        let colour = if pic.ok {
            crate::theme::tokens_of(ui).success
        } else {
            crate::theme::tokens_of(ui).danger
        };
        ui.colored_label(colour, pic.message.clone());
        for e in pic.errors.iter().chain(pic.warnings.iter()) {
            crate::theme::panel::note(ui, e.as_str());
        }
        ui.label(format!(
            "Stock {} x {} x {} mm, margin {} mm; {:.0} % used",
            plain_mm(pic.width),
            plain_mm(pic.height),
            plain_mm(pic.thickness),
            plain_mm(pic.margin),
            pic.used_percent
        ));
        ui.label(format!(
            "Tool {} mm, lead {} mm",
            plain_mm(pic.tool_diameter),
            plain_mm(pic.lead_length)
        ));
        let mut cmd: Option<(&'static str, Value)> = None;
        let mut pick: Option<i64> = None;
        ui.horizontal_wrapped(|ui| {
            let add = ui.button("Add a part");
            add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add a part"));
            if crate::tips::on(add, "cam:Add a part", "Add a part", None).clicked() {
                self.ask_file(crate::files::Purpose::Place);
            }
            let nest = ui.button("Lay out again");
            nest.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Lay out again"));
            if crate::tips::on(nest, "cam:Lay out again", "Lay out again", None).clicked() {
                cmd = Some(("cam.arrange", json!({})));
            }
        });
        crate::theme::panel::section(ui, "Parts");
        if pic.parts.is_empty() {
            crate::theme::panel::empty(ui, "None yet. Add a part.");
        }
        for p in &pic.parts {
            ui.vertical(|ui| {
                let on = self.cam_sel == Some(p.id);
                let mut text = RichText::new(p.name.clone());
                if p.suppressed {
                    text = text.weak();
                }
                if p.error.is_some() {
                    text = text.color(crate::theme::tokens_of(ui).danger);
                }
                let r = crate::theme::paint::selectable_row(ui, on, text);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, on, p.name.clone())
                });
                let r = match &p.error {
                    Some(e) => r.on_hover_text(e.as_str()),
                    None => r,
                };
                if r.clicked() {
                    pick = Some(p.id);
                }
                ui.horizontal_wrapped(|ui| {
                    crate::theme::panel::indent(ui, 1);
                    for (k, axis, value) in [(0usize, "X", p.position[0]), (1, "Y", p.position[1])]
                    {
                        ui.label(axis);
                        let key = format!(
                            "cam|{}|{}|{k}",
                            self.docs[a].id.clone().unwrap_or_default(),
                            p.id
                        );
                        let shown = crate::params::trim_number(value);
                        let buf = self
                            .sheet_buf
                            .entry(key.clone())
                            .or_insert_with(|| shown.clone());
                        let t = ui.add(egui::TextEdit::singleline(buf).desired_width(52.0));
                        t.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::TextEdit,
                                true,
                                format!("{} {axis}", p.name),
                            )
                        });
                        if t.lost_focus() {
                            if *buf != shown
                                && let Ok(n) = buf.trim().parse::<f64>()
                                && ui.input(|inp| {
                                    inp.key_pressed(egui::Key::Enter)
                                        || inp.key_pressed(egui::Key::Tab)
                                })
                            {
                                let mut pos = p.position;
                                pos[k] = n;
                                cmd =
                                    Some(("cam.move_part", json!({"part": p.id, "position": pos})));
                            }
                            self.sheet_buf.remove(&key);
                        } else if !t.has_focus() && *buf != shown {
                            self.sheet_buf.remove(&key);
                        }
                    }
                    ui.label("Turn");
                    let key = format!(
                        "cam|{}|{}|r",
                        self.docs[a].id.clone().unwrap_or_default(),
                        p.id
                    );
                    let shown = crate::params::trim_number(p.rotation);
                    let buf = self
                        .sheet_buf
                        .entry(key.clone())
                        .or_insert_with(|| shown.clone());
                    let t = ui.add(egui::TextEdit::singleline(buf).desired_width(44.0));
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{} turn", p.name))
                    });
                    if t.lost_focus() {
                        if *buf != shown
                            && let Ok(n) = buf.trim().parse::<f64>()
                            && ui.input(|inp| {
                                inp.key_pressed(egui::Key::Enter) || inp.key_pressed(egui::Key::Tab)
                            })
                        {
                            cmd = Some(("cam.move_part", json!({"part": p.id, "rotation": n})));
                        }
                        self.sheet_buf.remove(&key);
                    } else if !t.has_focus() && *buf != shown {
                        self.sheet_buf.remove(&key);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    crate::theme::panel::indent(ui, 1);
                    let mut mirror = p.mirror;
                    let m = crate::theme::paint::checkbox(ui, &mut mirror, "Mirror");
                    m.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            p.mirror,
                            format!("{} mirrored", p.name),
                        )
                    });
                    if m.changed() {
                        cmd = Some(("cam.move_part", json!({"part": p.id, "mirror": mirror})));
                    }
                    let mut sup = p.suppressed;
                    let s = crate::theme::paint::checkbox(ui, &mut sup, "Left out");
                    s.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            p.suppressed,
                            format!("{} left out", p.name),
                        )
                    });
                    if s.changed() {
                        cmd = Some(("cam.set_part", json!({"part": p.id, "suppressed": sup})));
                    }
                    let name = format!("Remove {}", p.name);
                    if crate::dialogshell::remove_button_for(ui, &name, "cam:Remove part", None)
                        .clicked()
                    {
                        cmd = Some(("cam.remove_part", json!({"part": p.id})));
                    }
                });
            });
        }
        // the cuts, in the order they are made
        ui.add_space(crate::theme::space::MD);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Cuts")
                    .size(crate::theme::text::CAPTION)
                    .color(crate::theme::tokens_of(ui).text_muted),
            );
            let c = crate::theme::paint::checkbox(ui, &mut self.show_toolpath, "Show the toolpath");
            c.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    true,
                    self.show_toolpath,
                    "Show the toolpath",
                )
            });
        });
        if pic.cuts.is_empty() {
            crate::theme::panel::empty(ui, "None yet.");
        }
        for c in &pic.cuts {
            let text = format!("{}. {}: {}", c.order, c.part, c.summary);
            if c.ok {
                ui.label(text);
            } else {
                ui.colored_label(crate::theme::tokens_of(ui).danger, text);
            }
        }
        if let Some(id) = pick {
            self.cam_sel = Some(id);
        }
        if let Some((name, args)) = cmd {
            self.cam_command(name, args);
        }
    }
}

/// Whether a closed run of points bends only one way, so that a shape can fill it.
fn is_convex(points: &[[f64; 2]]) -> bool {
    let n = points.len();
    if n < 4 {
        return false;
    }
    let mut sign = 0.0_f64;
    for k in 0..n - 1 {
        let (a, b, c) = (points[k], points[k + 1], points[(k + 2) % (n - 1)]);
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() < 1e-9 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

/// A size in millimetres as a person writes it: no exponent, at most three decimals, no
/// trailing zeros (1500, 3.175, 0.5).
pub fn plain_mm(x: f64) -> String {
    if !x.is_finite() {
        return "?".to_owned();
    }
    let s = format!("{x:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

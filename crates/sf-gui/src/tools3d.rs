//! What the person does in the view besides turning it: measure between two points of the model,
//! and cut the model open to look inside.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Stroke, WidgetInfo, WidgetType, pos2,
};
use sf_viewport::Section;

use crate::shell::Shell;

impl Shell {
    /// The measurement in the view: the points, the line between them and what it comes to.
    pub fn measure_overlay(&self, ui: &egui::Ui, view: Rect, i: usize) {
        let doc = &self.docs[i];
        if doc.measure.is_empty() {
            return;
        }
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let to = |p: [f64; 3]| {
            doc.camera
                .project(p, w, h)
                .map(|(x, y, _)| pos2(view.left() + x as f32, view.top() + y as f32))
        };
        let painter = ui.painter_at(view);
        let ink = Color32::from_rgb(255, 214, 80);
        let pts: Vec<Pos2> = doc.measure.iter().filter_map(|p| to(*p)).collect();
        if let [a, b] = pts[..] {
            painter.line_segment([a, b], Stroke::new(2.0, ink));
        }
        for p in &pts {
            painter.circle_filled(*p, 4.0, ink);
            painter.circle_stroke(*p, 6.0, Stroke::new(1.0, Color32::BLACK));
        }
        if let (Some((len, _)), [a, b]) = (doc.measurement(), &pts[..]) {
            let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0 - 12.0);
            let text = format!("{len:.2} mm");
            let galley =
                painter.layout_no_wrap(text.clone(), FontId::proportional(13.0), Color32::BLACK);
            let r = Rect::from_center_size(mid, galley.size() + egui::vec2(10.0, 4.0));
            painter.rect_filled(r, 3.0, ink);
            painter.text(
                mid,
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(13.0),
                Color32::BLACK,
            );
        }
    }

    /// The window that sets where the model is cut and which side stays.
    pub fn section_ui(&mut self, ctx: &egui::Context) {
        if !self.section_open {
            return;
        }
        let i = self.active;
        let mut open = true;
        let bounds = self.docs.get(i).and_then(|d| d.bounds);
        let mut new: Option<Option<Section>> = None;
        let win = self.centred(egui::Window::new("Section"));
        win.open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let Some((lo, hi)) = bounds else {
                    ui.label("There is nothing to cut yet.");
                    return;
                };
                let cur = self.docs[i].section;
                let mut on = cur.is_some();
                let mut s = cur
                    .or_else(|| self.docs[i].default_section())
                    .unwrap_or(Section {
                        axis: 0,
                        position: 0.0,
                        keep_below: true,
                    });
                let before = (on, s);
                let c = ui.checkbox(&mut on, "Cut the model open");
                c.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Checkbox, true, on, "Cut the model open")
                });
                ui.horizontal(|ui| {
                    for (axis, name) in ["X", "Y", "Z"].iter().enumerate() {
                        let r = ui.radio_value(&mut s.axis, axis, *name);
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::RadioButton,
                                true,
                                s.axis == axis,
                                format!("Cut across {name}"),
                            )
                        });
                    }
                });
                if s.axis != before.1.axis {
                    // another axis: through the middle of what is shown
                    s.position = (lo[s.axis] + hi[s.axis]) / 2.0;
                }
                let r = ui.add(
                    egui::Slider::new(&mut s.position, lo[s.axis]..=hi[s.axis])
                        .text("at")
                        .fixed_decimals(1),
                );
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Cut position"));
                let k = ui.checkbox(&mut s.keep_below, "Keep the smaller side");
                k.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        true,
                        s.keep_below,
                        "Keep the smaller side",
                    )
                });
                if (on, s) != before {
                    new = Some(on.then_some(s));
                }
            });
        if let Some(sec) = new {
            self.docs[i].section = sec;
            self.docs[i].dirty = true;
        }
        if !open {
            self.close_section();
        }
    }

    /// Close the Section window. The cut goes with it: a cut that stayed on with no window to
    /// show it was hard to find and hard to turn off.
    pub fn close_section(&mut self) {
        self.section_open = false;
        for d in &mut self.docs {
            if d.section.take().is_some() {
                d.dirty = true;
            }
        }
    }
}

//! What the person does in the view besides turning it: show what is measured (`measureui`),
//! and cut the model open to look inside.

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Stroke, WidgetInfo, WidgetType, pos2};
use sf_viewport::Section;

use crate::shell::Shell;

impl Shell {
    /// The measurement in the view: the picks, the line between them and what it comes to, in
    /// the document's unit (`crate::measureui`), in the colours of the look.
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
        let t = crate::theme::tokens_of(ui);
        let painter = ui.painter_at(view);
        let (ink, on_ink) = (t.accent, t.text_on_accent);
        let pts: Vec<Pos2> = doc.measure.iter().filter_map(|p| to(*p)).collect();
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]], Stroke::new(2.0, ink));
        }
        for p in &pts {
            painter.circle_filled(*p, 4.0, ink);
            painter.circle_stroke(*p, 6.0, Stroke::new(1.0, on_ink));
        }
        let text = crate::measureui::headline_text_in(&doc.measured, doc.system()).or_else(|| {
            // points set without picks (a script, a test): their distance
            doc.measurement().map(|(len, _)| doc.system().length(len))
        });
        let at = match &pts[..] {
            [a, b] => Some(pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0 - 12.0)),
            [a] => Some(pos2(a.x, a.y - 16.0)),
            [.., a] => Some(pos2(a.x, a.y - 16.0)),
            [] => None,
        };
        if let (Some(text), Some(mid)) = (text, at) {
            let font = FontId::proportional(13.0);
            let galley = painter.layout_no_wrap(text.clone(), font.clone(), on_ink);
            let r = Rect::from_center_size(mid, galley.size() + egui::vec2(10.0, 4.0));
            painter.rect_filled(r, 3.0, ink);
            painter.text(mid, Align2::CENTER_CENTER, text, font, on_ink);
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
        // (tall: with four planes it may use the whole window, not just the view)
        let win = self
            .centred_tall(egui::Window::new("Section"))
            .resizable(false);
        let head = crate::dialogshell::Head::new("Section")
            .purpose(crate::dialogshell::purpose_of("Section"))
            .closable();
        let shown = crate::dialogshell::show(ctx, egui::Id::new("Section"), win, &head, |ui| {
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
            let c = crate::theme::paint::checkbox(ui, &mut on, "Cut the model open");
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
            let r = crate::theme::paint::slider(
                ui,
                egui::Slider::new(&mut s.position, lo[s.axis]..=hi[s.axis])
                    .text("at")
                    .fixed_decimals(1),
            );
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Cut position"));
            let k = crate::theme::paint::checkbox(ui, &mut s.keep_below, "Keep the smaller side");
            k.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    true,
                    s.keep_below,
                    "Keep the smaller side",
                )
            });
            // in an assembly the cut can be kept in the file (`compvis.rs`)
            self.keep_cut_ui(ui);
            // more planes, the caps and what is left whole (`sectionstyleui`)
            self.section_more_ui(ui);
            if (on, s) != before {
                new = Some(on.then_some(s));
            }
        });
        if shown.closed {
            open = false;
        }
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

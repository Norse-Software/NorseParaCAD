//! Cosmetic threads in the 3D view: a thread that is noted, not cut (a tapped hole or a thread
//! feature without "Cut the thread as shape"), drawn over the picture of the part as thin dashed
//! rings and lines at the thread's line (the major diameter in a hole, the minor one on a shaft),
//! with its callout at the start, on a small plate of the overlay colour with a hairline edge in
//! the strong text (run 6: thin accent text over the accent rings could not be read). They are
//! painted by egui over the viewport, like the sketches
//! and the work geometry, from the description each such feature has in the scene
//! (`FeatureRow::outline`, the cosmetic threads of its build report).

use eframe::egui::{self, Pos2, Rect, Stroke, Ui, pos2, vec2};
use sf_bridge::FeatureRow;
use sf_part::cosmetic::{CosmeticThread, REPORT_KEY, of_report};
use sf_viewport::OrbitCamera;

use crate::sketch3d::{Sketch3d, dashes};

/// One cosmetic thread that was painted, for tests: the feature that noted it, its callout, and
/// the points of its lines on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Painted {
    pub feature: i64,
    pub callout: String,
    pub internal: bool,
    /// How many lines (rings and lines along it) were drawn.
    pub lines: usize,
    /// Every point of its lines on the screen.
    pub at: Vec<Pos2>,
    /// Where its callout's plate is on the screen (none when the start is behind the camera).
    pub plate: Option<Rect>,
}

/// The callout's text size (points).
pub const CALLOUT_SIZE: f32 = crate::theme::text::SMALL;

/// The cosmetic threads a feature of the scene notes.
pub fn threads_of(f: &FeatureRow) -> Vec<CosmeticThread> {
    f.outline
        .as_ref()
        .filter(|o| o.get(REPORT_KEY).is_some())
        .map(of_report)
        .unwrap_or_default()
}

impl Sketch3d {
    /// Paint the cosmetic threads of the part over `view`.
    pub fn paint_threads(
        &mut self,
        ui: &Ui,
        view: Rect,
        cam: &OrbitCamera,
        features: &[FeatureRow],
    ) {
        self.thread_painted.clear();
        let painter = ui.painter_at(view);
        let t = crate::theme::tokens_of(ui);
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let project = |p: [f64; 3]| -> Option<Pos2> {
            cam.project(p, w, h)
                .map(|(x, y, _)| pos2(view.min.x + x as f32, view.min.y + y as f32))
        };
        for f in features.iter().filter(|f| !f.suppressed) {
            for thread in threads_of(f) {
                let stroke = Stroke::new(1.0, t.accent);
                let mut at = Vec::new();
                let mut count = 0;
                for line in thread.lines_3d() {
                    let pts: Vec<Pos2> = line.iter().filter_map(|p| project(*p)).collect();
                    if pts.len() != line.len() || pts.len() < 2 {
                        continue;
                    }
                    for [a, b] in dashes(&pts, 4.0, 3.0) {
                        painter.line_segment([a, b], stroke);
                    }
                    count += 1;
                    at.extend(pts);
                }
                if count == 0 {
                    continue;
                }
                let callout = thread.callout();
                let plate = project(thread.ring(0.0, 4)[0]).map(|p| {
                    let galley = painter.layout_no_wrap(
                        callout.clone(),
                        egui::FontId::proportional(CALLOUT_SIZE),
                        t.text_strong,
                    );
                    let pad = vec2(crate::theme::space::SM, crate::theme::space::XS);
                    let plate = Rect::from_min_size(
                        p + vec2(4.0, -4.0 - galley.size().y - 2.0 * pad.y),
                        galley.size() + 2.0 * pad,
                    );
                    painter.rect(
                        plate,
                        crate::theme::radius::SM,
                        t.overlay,
                        Stroke::new(crate::theme::stroke::HAIRLINE, t.border_strong),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(plate.min + pad, galley, t.text_strong);
                    plate
                });
                self.thread_painted.push(Painted {
                    feature: f.id,
                    callout,
                    internal: thread.internal,
                    lines: count,
                    at,
                    plate,
                });
            }
        }
    }
}

//! Work planes, axes, points and coordinate systems in the 3D view. They are painted by egui over
//! the picture of the part (like the dashed sketches), from the description each work feature has
//! in the scene (`FeatureRow::outline`). The eye in front of one in the Model tree turns it off or
//! on; one that is being made in a dialog is drawn in the colour of a preview.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Ui, pos2};
use serde_json::Value;
use sf_bridge::FeatureRow;
use sf_viewport::OrbitCamera;

use crate::sketch3d::Sketch3d;

/// The kinds of feature drawn here.
pub fn is_work(kind: &str) -> bool {
    matches!(kind, "workplane" | "work_axis" | "work_point" | "ucs")
}

/// One thing that was painted, for tests: the feature it belongs to, and where on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Painted {
    pub feature: i64,
    pub kind: String,
    /// The points of it on the screen: a plane's four corners, an axis's two ends, a point's place.
    pub at: Vec<Pos2>,
}

fn v3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

fn along(o: [f64; 3], d: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| o[i] + d[i] * t)
}

/// The lines of one work feature in space: runs of points, and the marks that are only a point.
pub struct Shape3d {
    pub lines: Vec<Vec<[f64; 3]>>,
    pub dots: Vec<[f64; 3]>,
    /// Where the name is written.
    pub label: Option<[f64; 3]>,
}

pub fn shape_of(outline: &Value, size: f64) -> Option<Shape3d> {
    let kind = outline.get("work")?.as_str()?;
    match kind {
        "plane" => {
            let (o, x, y) = (
                v3(&outline["origin"])?,
                v3(&outline["x"])?,
                v3(&outline["y"])?,
            );
            let h = size / 2.0;
            let c = |a: f64, b: f64| [0, 1, 2].map(|i| o[i] + x[i] * a + y[i] * b);
            let ring = vec![c(-h, -h), c(h, -h), c(h, h), c(-h, h), c(-h, -h)];
            Some(Shape3d {
                label: Some(c(h, h)),
                lines: vec![ring],
                dots: vec![],
            })
        }
        "axis" => {
            let (o, d) = (v3(&outline["origin"])?, v3(&outline["dir"])?);
            let (a, b) = (along(o, d, -size), along(o, d, size));
            Some(Shape3d {
                lines: vec![vec![a, b]],
                dots: vec![o],
                label: Some(b),
            })
        }
        "point" => {
            let p = v3(&outline["at"])?;
            let k = size / 12.0;
            let cross = |d: [f64; 3]| vec![along(p, d, -k), along(p, d, k)];
            Some(Shape3d {
                lines: vec![
                    cross([1.0, 0.0, 0.0]),
                    cross([0.0, 1.0, 0.0]),
                    cross([0.0, 0.0, 1.0]),
                ],
                dots: vec![p],
                label: Some(p),
            })
        }
        "ucs" => {
            let (o, x, y, z) = (
                v3(&outline["origin"])?,
                v3(&outline["x"])?,
                v3(&outline["y"])?,
                v3(&outline["z"])?,
            );
            let len = size / 3.0;
            Some(Shape3d {
                lines: vec![
                    vec![o, along(o, x, len)],
                    vec![o, along(o, y, len)],
                    vec![o, along(o, z, len)],
                ],
                dots: vec![o],
                label: Some(along(o, x, len)),
            })
        }
        _ => None,
    }
}

fn colour_of(kind: &str, preview: bool, t: &crate::theme::Tokens) -> Color32 {
    if preview {
        return t.view_selected;
    }
    match kind {
        "axis" => t.accent,
        "point" => t.success,
        "ucs" => t.text_muted,
        _ => t.view_hover,
    }
}

impl Sketch3d {
    /// Whether the work feature is drawn: what the eye says, else yes (no for a plane the program
    /// made for its own construction).
    pub fn work_visible(&self, f: &FeatureRow) -> bool {
        let internal = f
            .outline
            .as_ref()
            .is_some_and(|o| o["internal"] == serde_json::json!(true));
        self.work_toggles.get(&f.id).copied().unwrap_or(!internal)
    }

    /// The eye of the tree.
    pub fn work_toggle(&mut self, f: &FeatureRow) {
        let now = self.work_visible(f);
        self.work_toggles.insert(f.id, !now);
    }

    /// Paint the work geometry over `view`. `size` is how big to draw a plane or an axis (from
    /// the part: a third of its longest side).
    pub fn paint_work(
        &mut self,
        ui: &Ui,
        view: Rect,
        cam: &OrbitCamera,
        features: &[FeatureRow],
        size: f64,
    ) {
        self.work_painted.clear();
        let painter = ui.painter_at(view);
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let preview = self.work_preview.clone();
        let shown: Vec<(&FeatureRow, bool)> = features
            .iter()
            .filter(|f| is_work(&f.kind) && !f.suppressed && self.work_visible(f))
            .map(|f| (f, false))
            .chain(preview.iter().map(|f| (f, true)))
            .collect();
        for (f, is_preview) in shown {
            let Some(shape) = f.outline.as_ref().and_then(|o| shape_of(o, size)) else {
                continue;
            };
            let kind = f
                .outline
                .as_ref()
                .and_then(|o| o["work"].as_str())
                .unwrap_or("plane")
                .to_owned();
            let colour = colour_of(&kind, is_preview, &crate::theme::tokens_of(ui));
            let project = |p: [f64; 3]| -> Option<Pos2> {
                cam.project(p, w, h)
                    .map(|(x, y, _)| pos2(view.min.x + x as f32, view.min.y + y as f32))
            };
            let mut at: Vec<Pos2> = Vec::new();
            for line in &shape.lines {
                let pts: Vec<Pos2> = line.iter().filter_map(|p| project(*p)).collect();
                if pts.len() != line.len() {
                    continue;
                }
                painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.6, colour)));
                if kind == "plane" {
                    // a faint fill, so the sheet is seen as a sheet
                    painter.add(egui::Shape::convex_polygon(
                        pts[..4.min(pts.len())].to_vec(),
                        colour.gamma_multiply(0.12),
                        Stroke::NONE,
                    ));
                }
                at.extend(pts);
            }
            for d in &shape.dots {
                if let Some(p) = project(*d) {
                    painter.circle_filled(p, 3.0, colour);
                    if kind == "point" {
                        at.push(p);
                    }
                }
            }
            if let Some(p) = shape.label.and_then(project) {
                painter.text(
                    p + egui::vec2(4.0, -4.0),
                    egui::Align2::LEFT_BOTTOM,
                    &f.name,
                    egui::FontId::proportional(11.0),
                    colour,
                );
            }
            self.work_painted.push(Painted {
                feature: f.id,
                kind,
                at,
            });
        }
    }
}

/// The eye in front of a work feature in the Model tree.
pub fn eye(ui: &mut Ui, name: &str, on: bool) -> egui::Response {
    crate::sketch3d::eye_for(ui, "work feature", name, on)
}

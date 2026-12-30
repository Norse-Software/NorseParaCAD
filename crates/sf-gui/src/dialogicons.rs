//! The rows of picture buttons of a feature window: what the new shape does to the part
//! (Join, Cut, Intersect, New body) and which way it goes from the sketch (one way, the other
//! way, both ways, two lengths). Each button is a drawing (its word is in the tip), and the word
//! of the one that is chosen stands after the row.

use eframe::egui::{
    self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, WidgetInfo, WidgetType, pos2, vec2,
};
use serde_json::{Value, json};

use crate::featuredlg::Values;

/// The operation values, their captions and tip keys.
const OPERATIONS: [(&str, &str, &str); 4] = [
    ("join", "Join", "extrude:Join"),
    ("cut", "Cut", "extrude:Cut"),
    ("intersect", "Intersect", "extrude:Intersect"),
    ("new", "New body", "extrude:New body"),
];

/// Which way: caption, tip key.
const DIRECTIONS: [(&str, &str); 4] = [
    ("One way", "extrude:One way"),
    ("Flipped", "extrude:Flipped"),
    ("Both ways", "extrude:Both ways"),
    ("Two distances", "extrude:Two distances"),
];

/// The tip keys of these buttons (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 9] = [
    "plane:Distance slider",
    "extrude:Join",
    "extrude:Cut",
    "extrude:Intersect",
    "extrude:New body",
    "extrude:One way",
    "extrude:Flipped",
    "extrude:Both ways",
    "extrude:Two distances",
];

const SIZE: egui::Vec2 = vec2(38.0, 32.0);

/// The width of the word before a row, so that the rows stand under one another.
const LABEL: f32 = 66.0;

fn button(
    ui: &mut egui::Ui,
    on: bool,
    caption: &str,
    name: &str,
    tip: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32, Color32),
) -> bool {
    let t = crate::theme::tokens_of(ui);
    let (rect, r) = ui.allocate_exact_size(SIZE, Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, name));
    let (fill, edge) = if on {
        (t.accent_soft, t.accent)
    } else if r.hovered() {
        (t.hover, t.border)
    } else {
        (t.well, t.border)
    };
    ui.painter().rect(
        rect,
        crate::theme::radius::SM,
        fill,
        Stroke::new(if on { 1.5 } else { 1.0 }, edge),
        StrokeKind::Inside,
    );
    let ink = ui.visuals().text_color();
    let art = Rect::from_center_size(rect.center(), vec2(28.0, 26.0));
    draw(ui.painter(), art, ink, t.accent);
    crate::tips::on(r, tip, caption, None).clicked()
}

/// The old body (lower left) and the new shape (upper right), filled as the operation keeps them.
fn operation_art(p: &egui::Painter, r: Rect, ink: Color32, fill: Color32, op: &str) {
    let a = Rect::from_min_size(pos2(r.left(), r.top() + 8.0), vec2(18.0, 18.0));
    let b = Rect::from_min_size(pos2(r.left() + 10.0, r.top()), vec2(18.0, 18.0));
    let (a, b) = if op == "new" {
        (
            a.shrink(2.0).translate(vec2(-3.0, 0.0)),
            b.shrink(2.0).translate(vec2(3.0, 0.0)),
        )
    } else {
        (a, b)
    };
    match op {
        "join" => {
            p.rect_filled(a, 0.0, fill);
            p.rect_filled(b, 0.0, fill);
        }
        "cut" => {
            p.rect_filled(a, 0.0, fill);
            p.rect_filled(
                a.intersect(b),
                0.0,
                p.ctx().global_style().visuals.panel_fill,
            );
        }
        "intersect" => {
            p.rect_filled(a.intersect(b), 0.0, fill);
        }
        _ => {
            p.rect_filled(b, 0.0, fill);
        }
    }
    let edge = Stroke::new(1.2, ink);
    p.rect_stroke(a, 0.0, edge, StrokeKind::Inside);
    p.rect_stroke(b, 0.0, edge, StrokeKind::Inside);
}

/// The sketch as a line, and arrows from it.
fn direction_art(p: &egui::Painter, r: Rect, ink: Color32, fill: Color32, which: usize) {
    let c = r.center();
    let arrow = |to: Pos2| {
        let from = pos2(to.x, c.y);
        let back = if to.y < c.y { 5.0 } else { -5.0 };
        let s = Stroke::new(2.0, fill);
        p.line_segment([from, to], s);
        p.line_segment([to, to + vec2(-4.0, back)], s);
        p.line_segment([to, to + vec2(4.0, back)], s);
    };
    match which {
        0 => arrow(pos2(c.x, r.top())),
        1 => arrow(pos2(c.x, r.bottom())),
        2 => {
            arrow(pos2(c.x, r.top() + 2.0));
            arrow(pos2(c.x, r.bottom() - 2.0));
        }
        _ => {
            arrow(pos2(c.x, r.top()));
            arrow(pos2(c.x, c.y + 8.0));
        }
    }
    p.line_segment(
        [pos2(r.left(), c.y), pos2(r.right(), c.y)],
        Stroke::new(1.5, ink),
    );
}

fn word(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(
        vec2(LABEL, SIZE.y),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(LABEL);
            ui.label(text);
        },
    );
}

/// The operation as four buttons, in the order of `options`.
pub fn operation_row(
    ui: &mut egui::Ui,
    label: &str,
    key: &str,
    options: &[(&str, &str)],
    values: &mut Values,
) {
    let cur = values
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        word(ui, label);
        for (value, words) in options {
            let Some((_, caption, tip)) = OPERATIONS.iter().find(|o| o.0 == *value) else {
                continue;
            };
            let name = format!("{label}: {words}");
            let draw = |p: &egui::Painter, r, ink, fill| operation_art(p, r, ink, fill, value);
            if button(ui, cur == *value, caption, &name, tip, draw) {
                values.insert(key.to_owned(), json!(value));
            }
        }
        if let Some((_, caption, _)) = OPERATIONS.iter().find(|o| o.0 == cur) {
            ui.label(egui::RichText::new(*caption).weak());
        }
    });
}

/// The direction of an extrude: it sets "Reverse the direction" and, for both ways and two
/// sizes, the Extent.
pub fn direction_row(ui: &mut egui::Ui, label: &str, values: &mut Values) {
    let reversed = values.get("reversed").and_then(Value::as_bool) == Some(true);
    let extent = values
        .get("extent")
        .and_then(Value::as_str)
        .unwrap_or("distance")
        .to_owned();
    let chosen = match extent.as_str() {
        "symmetric" => 2,
        "two_distances" => 3,
        _ => usize::from(reversed),
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        word(ui, "Direction");
        for (i, (caption, tip)) in DIRECTIONS.iter().enumerate() {
            // (the second button keeps the name the tick box had)
            let name = if i == 1 {
                label.to_owned()
            } else {
                format!("Direction: {caption}")
            };
            let draw = |p: &egui::Painter, r, ink, fill| direction_art(p, r, ink, fill, i);
            if button(ui, chosen == i, caption, &name, tip, draw) {
                match i {
                    2 => values.insert("extent".into(), json!("symmetric")),
                    3 => values.insert("extent".into(), json!("two_distances")),
                    _ => {
                        if matches!(extent.as_str(), "symmetric" | "two_distances") {
                            values.insert("extent".into(), json!("distance"));
                        }
                        // (Flipped pressed again goes back to one way)
                        values.insert("reversed".into(), json!(i == 1 && chosen != 1))
                    }
                };
            }
        }
        ui.label(egui::RichText::new(DIRECTIONS[chosen].0).weak());
    });
}

/// The range of the slider under a plane's distance, each way from the plane it is measured from.
pub const DISTANCE_RANGE: f64 = 200.0;

/// A slider under the plane window's `Distance` field, to drag the plane into place while the view
/// shows where it goes. It follows the number in the field (so the two always agree) and is grey
/// when the field holds a formula, which a slider cannot show.
pub fn distance_slider(ui: &mut egui::Ui, key: &str, values: &mut Values) {
    let text = values
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let parsed = if text.is_empty() {
        Some(0.0)
    } else {
        text.parse::<f64>().ok().filter(|v| v.is_finite())
    };
    let mut v = parsed.unwrap_or(0.0);
    let changed = ui
        .horizontal(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 12.0).clamp(80.0, 260.0);
            let r = ui
                .add_enabled_ui(parsed.is_some(), |ui| {
                    crate::theme::paint::slider(
                        ui,
                        egui::Slider::new(&mut v, -DISTANCE_RANGE..=DISTANCE_RANGE)
                            .show_value(false)
                            .step_by(0.5)
                            .clamping(egui::SliderClamping::Never),
                    )
                })
                .inner;
            r.widget_info(|| WidgetInfo::slider(parsed.is_some(), v, "Distance slider"));
            crate::tips::on(r, "plane:Distance slider", "Distance slider", None).changed()
        })
        .inner;
    if changed {
        values.insert(key.to_owned(), json!(format!("{v}")));
    }
}

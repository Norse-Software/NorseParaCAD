//! The Template field of the Insert Template dialog: the templates of the library in a list, a
//! box for each parameter of the one chosen (with its default shown), and a place for each input
//! (a plane from the list, or the face selected in the 3D view).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::featuredlg::{FieldSpec, Values};

/// A line for a place that was chosen: a plane's name, or where the face is.
fn place_text(v: Option<&Value>, default: Option<&str>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(o) if o["near"].is_array() => {
            let at = o["near"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_f64)
                        .map(|x| format!("{x:.1}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            format!("face near ({at})")
        }
        _ => default.map_or_else(|| "(choose)".to_owned(), str::to_owned),
    }
}

/// The field. `templates` are the answer of `feature.template_list`, `planes` the planes of the
/// part (value, what is read), `selected_face` the faces selected in the view.
pub fn field(
    ui: &mut egui::Ui,
    fs: &FieldSpec,
    values: &mut Values,
    templates: &[Value],
    planes: &[(String, String)],
    selected_face: &[[f64; 3]],
) {
    let label = fs.label;
    let chosen = values
        .get(fs.key)
        .and_then(Value::as_str)
        .map(str::to_owned);
    ui.horizontal(|ui| {
        ui.label(label);
        let shown = chosen.clone().unwrap_or_else(|| {
            if templates.is_empty() {
                "(none saved)".to_owned()
            } else {
                "(choose)".to_owned()
            }
        });
        crate::featureui::combo(ui, label, fs.key, shown, |ui| {
            for t in templates {
                let name = t["name"].as_str().unwrap_or("");
                if ui
                    .selectable_label(chosen.as_deref() == Some(name), name)
                    .clicked()
                {
                    values.insert(fs.key.to_owned(), json!(name));
                    values.insert("values".to_owned(), json!({}));
                    values.insert("inputs".to_owned(), json!({}));
                }
            }
        });
    });
    if templates.is_empty() {
        ui.label(
            RichText::new("The library has no templates. Save one with Save Template.").weak(),
        );
        return;
    }
    let Some(t) = templates
        .iter()
        .find(|t| t["name"].as_str() == chosen.as_deref())
    else {
        return;
    };
    if let Some(d) = t["description"].as_str().filter(|d| !d.is_empty()) {
        ui.label(RichText::new(d).weak());
    }
    let mut typed = values
        .get("values")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut changed = false;
    for p in t["parameters"].as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or("");
        let unit = p["unit"].as_str().unwrap_or("");
        ui.horizontal(|ui| {
            ui.label(if unit.is_empty() {
                name.to_owned()
            } else {
                format!("{name} ({unit})")
            });
            let mut text = typed
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let r = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text(p["default"].as_str().unwrap_or(""))
                    .desired_width(90.0),
            );
            r.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::TextEdit,
                    true,
                    format!("Template parameter {name}"),
                )
            });
            if r.changed() {
                typed.insert(name.to_owned(), json!(text));
                changed = true;
            }
        });
    }
    if changed {
        values.insert("values".to_owned(), Value::Object(typed));
    }
    let mut placed = values
        .get("inputs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut moved = false;
    for i in t["inputs"].as_array().into_iter().flatten() {
        let name = i["name"].as_str().unwrap_or("");
        let default = i["default"].as_str();
        ui.horizontal(|ui| {
            ui.label(format!("{name} on"));
            let shown = place_text(placed.get(name), default);
            crate::featureui::combo(
                ui,
                &format!("Template input {name}"),
                ("template_input", name.to_owned()),
                shown,
                |ui| {
                    for (value, text) in planes {
                        if ui.selectable_label(false, text).clicked() {
                            placed.insert(name.to_owned(), json!(value));
                            moved = true;
                        }
                    }
                },
            );
            let any = !selected_face.is_empty();
            let b = ui.add_enabled(any, egui::Button::new("Use selected face"));
            b.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    any,
                    format!("Use selected face for {name}"),
                )
            });
            let b = crate::tips::on(
                b,
                "dialog:Use selected face",
                "Use selected face",
                (!any).then_some("Select a flat face in the 3D view first."),
            );
            if b.clicked()
                && any
                && let Some(p) = selected_face.last()
            {
                placed.insert(name.to_owned(), json!({"near": p}));
                moved = true;
            }
        });
    }
    if moved {
        values.insert("inputs".to_owned(), Value::Object(placed));
    }
}

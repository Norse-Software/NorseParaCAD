//! The fields of a dialog that name work geometry: a plane, an axis or a coordinate system of the
//! part from a list, and a point that is typed or a work point from a list.

use eframe::egui::{self, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_bridge::FeatureRow;

use crate::featuredlg::{FieldSpec, Values};

/// The names the work features of a part have, for the lists in dialogs.
#[derive(Debug, Default, Clone)]
pub struct WorkNames {
    /// (value, what the person reads): the standard planes, work planes, planes of a system.
    pub planes: Vec<(String, String)>,
    pub axes: Vec<(String, String)>,
    pub work_axes: Vec<(String, String)>,
    pub points: Vec<String>,
    pub systems: Vec<(String, String)>,
    /// The flanges of a sheet-metal part (feature number, name), after "the plate edge".
    pub flanges: Vec<(String, String)>,
    /// The same without the first entry, for fields that must name a flange.
    pub flanges_only: Vec<(String, String)>,
}

impl WorkNames {
    pub fn from_features(features: &[FeatureRow]) -> WorkNames {
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let mut n = WorkNames {
            planes: vec![
                pair("XY", "XY plane"),
                pair("XZ", "XZ plane"),
                pair("YZ", "YZ plane"),
            ],
            axes: vec![
                pair("X", "X axis"),
                pair("Y", "Y axis"),
                pair("Z", "Z axis"),
            ],
            work_axes: vec![pair("", "(none)")],
            points: Vec::new(),
            systems: vec![pair("", "(the world)")],
            flanges: vec![pair("", "(the edge of the plate)")],
            flanges_only: Vec::new(),
        };
        for f in features.iter().filter(|f| !f.suppressed) {
            match f.kind.as_str() {
                "workplane" => n.planes.push(pair(&f.name, &f.name)),
                "work_axis" => {
                    n.axes.push(pair(&f.name, &f.name));
                    n.work_axes.push(pair(&f.name, &f.name));
                }
                "work_point" => n.points.push(f.name.clone()),
                "sheet_flange" | "sheet_contour" | "sheet_hem" => {
                    n.flanges.push(pair(&f.id.to_string(), &f.name));
                    n.flanges_only.push(pair(&f.id.to_string(), &f.name));
                }
                "ucs" => {
                    n.systems.push(pair(&f.name, &f.name));
                    for short in ["XY", "XZ", "YZ"] {
                        let name = format!("{} {short}", f.name);
                        n.planes.push((name.clone(), name));
                    }
                }
                _ => {}
            }
        }
        n
    }

    fn list(&self, which: &str) -> &[(String, String)] {
        match which {
            "plane" => &self.planes,
            "axis" => &self.axes,
            "work_axis" => &self.work_axes,
            "flange" => &self.flanges,
            "flange_only" => &self.flanges_only,
            _ => &self.systems,
        }
    }
}

/// A plane, axis or coordinate system chosen from a list.
pub fn named_field(
    ui: &mut egui::Ui,
    fs: &FieldSpec,
    which: &str,
    values: &mut Values,
    names: &WorkNames,
) {
    let cur = values
        .get(fs.key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let list = names.list(which);
    let shown = list
        .iter()
        .find(|(v, _)| *v == cur)
        .map_or_else(|| cur.clone(), |(_, l)| l.clone());
    ui.horizontal(|ui| {
        ui.label(fs.label);
        crate::featureui::combo(ui, fs.label, fs.key, shown, |ui| {
            for (v, l) in list {
                if ui.selectable_label(cur == *v, l).clicked() {
                    values.insert(fs.key.to_owned(), json!(v));
                }
            }
        });
    });
}

const TYPED: &str = "Typed coordinates";

/// A point: three typed numbers, or a work point picked from a list.
pub fn point_field(ui: &mut egui::Ui, fs: &FieldSpec, values: &mut Values, names: &WorkNames) {
    let label = fs.label;
    let by_name = values
        .get(fs.key)
        .and_then(Value::as_str)
        .map(str::to_owned);
    ui.horizontal(|ui| {
        ui.label(label);
        crate::featureui::combo(
            ui,
            label,
            fs.key,
            by_name.clone().unwrap_or_else(|| TYPED.to_owned()),
            |ui| {
                if ui.selectable_label(by_name.is_none(), TYPED).clicked() {
                    values.insert(fs.key.to_owned(), json!(["0", "0", "0"]));
                }
                for p in &names.points {
                    if ui
                        .selectable_label(by_name.as_deref() == Some(p.as_str()), p)
                        .clicked()
                    {
                        values.insert(fs.key.to_owned(), json!(p));
                    }
                }
            },
        );
    });
    if by_name.is_some() {
        return;
    }
    let mut parts: Vec<String> = values
        .get(fs.key)
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .map(|x| x.as_str().unwrap_or("0").to_owned())
                .collect()
        })
        .unwrap_or_default();
    parts.resize(3, "0".into());
    ui.horizontal(|ui| {
        let mut changed = false;
        for (n, axis) in ["X", "Y", "Z"].iter().enumerate() {
            ui.label(*axis);
            let r = ui.add(egui::TextEdit::singleline(&mut parts[n]).desired_width(52.0));
            r.widget_info(|| {
                WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{label} {axis}"))
            });
            changed |= r.changed();
        }
        if changed {
            values.insert(fs.key.to_owned(), json!(parts));
        }
    });
}

//! Holding a constraint to what cannot be clicked in the view: the origin planes, axes and point of
//! a component or of the assembly, and a part's work planes, axes and points. Two lists under each
//! side of a constraint's dialog: whose, and which of them.

use eframe::egui::{self, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::featuredlg::Values;

/// The tips of the two lists, and of the fields of the Insert dialog.
pub const TIP_KEYS: [&str; 6] = [
    "dialog:Held by whose",
    "dialog:Held by which",
    "field:constraint:insert.a",
    "field:constraint:insert.b",
    "field:constraint:insert.offset",
    "field:constraint:insert.flip",
];

/// What the assembly itself is called in the list.
const ASSEMBLY: &str = "Assembly";
/// The planes, axes and point all have, and what each is called.
const ORIGIN: [(&str, &str); 7] = [
    ("XY", "XY plane"),
    ("XZ", "XZ plane"),
    ("YZ", "YZ plane"),
    ("X", "X axis"),
    ("Y", "Y axis"),
    ("Z", "Z axis"),
    ("origin", "Origin point"),
];

/// The work geometry of each component that can be held, by the component's name. (The copies of a
/// pattern stand where the pattern puts them and are left out.)
pub fn owners(info: Option<&sf_bridge::AssemblyInfo>) -> Vec<(String, Vec<String>)> {
    info.map(|i| {
        i.components
            .iter()
            .filter(|c| !c.suppressed && c.pattern.is_none())
            .map(|c| (c.name.clone(), c.work.clone()))
            .collect()
    })
    .unwrap_or_default()
}

/// Whether a side of this kind of constraint can be held so: not the edge a point or a cam's
/// follower runs along.
pub fn offered(feature_type: &str, key: &str) -> bool {
    key != "a" || !matches!(feature_type, "constraint:path" | "constraint:cam")
}

/// What a side holds, in words.
pub fn describe(side: &Value) -> Option<String> {
    let who = side["occurrence"].as_str();
    if let Some(d) = side["datum"].as_str() {
        let what = ORIGIN.iter().find(|o| o.0 == d).map_or(d, |o| o.1);
        return Some(format!("{}, {what}", who.unwrap_or(ASSEMBLY)));
    }
    let (what, k) = if let Some(f) = side.get("face") {
        ("face", f["index"].clone())
    } else {
        ("edge", side.get("edge")?["index"].clone())
    };
    Some(format!("{}, {what} {k}", who.unwrap_or("?")))
}

fn list(
    ui: &mut egui::Ui,
    name: String,
    salt: String,
    tip: &str,
    shown: String,
    enabled: bool,
    items: impl FnOnce(&mut egui::Ui),
) {
    let r = ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(salt)
            .selected_text(shown)
            .width(128.0)
            .show_ui(ui, items)
            .response
    });
    let r = r.inner;
    r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, enabled, &name));
    let why = (!enabled).then_some("Choose whose plane or axis first, in the list before this.");
    let _ = crate::tips::on(r, tip, &name, why);
}

/// The two lists of a side, `key` of the dialog's values, named after the field's `label`.
pub fn side_lists(
    ui: &mut egui::Ui,
    label: &str,
    key: &str,
    values: &mut Values,
    owners: &[(String, Vec<String>)],
) {
    // whose: what was chosen here, else that of the datum the side holds
    let kept = format!("_whose_{key}");
    let held = values.get(key).filter(|v| v["datum"].is_string()).cloned();
    // (0 is the assembly, as the command has it; a component may be called Assembly too)
    let whose: Option<Value> = values
        .get(&kept)
        .cloned()
        .or_else(|| held.as_ref().map(|h| h["occurrence"].clone()));
    let called = |w: &Value| w.as_str().unwrap_or(ASSEMBLY).to_owned();
    ui.horizontal(|ui| {
        let mut chosen = None;
        list(
            ui,
            format!("Plane or axis of, for {label}"),
            format!("whose-{key}"),
            TIP_KEYS[0],
            whose
                .as_ref()
                .map_or_else(|| "Plane or axis of".to_owned(), called),
            true,
            |ui| {
                for w in std::iter::once(json!(0)).chain(owners.iter().map(|o| json!(o.0))) {
                    if ui
                        .selectable_label(whose.as_ref() == Some(&w), called(&w))
                        .clicked()
                    {
                        chosen = Some(w);
                    }
                }
            },
        );
        if let Some(w) = chosen {
            // (another owner: what was held of the one before is let go)
            if held.is_some() {
                values.insert(key.to_owned(), Value::Null);
            }
            values.insert(kept, w);
        }
        let now = held.as_ref().and_then(|h| h["datum"].as_str());
        let shown = now.map_or("which", |d| {
            ORIGIN.iter().find(|o| o.0 == d).map_or(d, |o| o.1)
        });
        let mut picked = None;
        list(
            ui,
            format!("Plane or axis for {label}"),
            format!("which-{key}"),
            TIP_KEYS[1],
            shown.to_owned(),
            whose.is_some(),
            |ui| {
                let work = owners
                    .iter()
                    .find(|o| whose.as_ref().and_then(Value::as_str) == Some(o.0.as_str()))
                    .map_or(&[][..], |o| &o.1);
                for (d, l) in ORIGIN
                    .iter()
                    .copied()
                    .chain(work.iter().map(|w| (w.as_str(), w.as_str())))
                {
                    if ui.selectable_label(now == Some(d), l).clicked() {
                        picked = Some(d.to_owned());
                    }
                }
            },
        );
        if let (Some(d), Some(w)) = (picked, &whose) {
            values.insert(key.to_owned(), json!({"occurrence": w, "datum": d}));
        }
    });
}

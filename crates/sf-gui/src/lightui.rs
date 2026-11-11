//! The Light group of the Render window (F15.1a): a Lighting list (Daylight, Studio, Overcast,
//! Night, Custom) and, for Custom, the sun's direction and height, its strength and softness,
//! the sky's strength, the exposure and up to four lamps. What the window says is handed to
//! `view.render_realistic` and `anim.render` as `lighting`; nothing is worked out here except
//! checking the boxes. A box that does not hold a number in its range is said so in the group
//! and nothing is sent until it is mended.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// Lighting: what the person reads and the word the command takes.
pub const PRESETS: &[(&str, &str)] = &[
    ("Daylight", "daylight"),
    ("Studio", "studio"),
    ("Overcast", "overcast"),
    ("Night", "night"),
    ("Custom", "custom"),
];

/// The most lamps the window adds (the command takes the same).
pub const MAX_LAMPS: usize = 4;

/// The index of Custom in [`PRESETS`].
pub const CUSTOM: usize = 4;

/// One lamp, as the boxes hold it: text until it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LampBox {
    pub x: String,
    pub y: String,
    pub z: String,
    pub strength: String,
}

/// What the Light group says.
#[derive(Debug, Clone, PartialEq)]
pub struct LightUi {
    /// The place in [`PRESETS`].
    pub preset: usize,
    /// The way the sun stands, in degrees from 0 to 360 (0 north, towards +Y; 90 east, +X).
    pub direction: f64,
    /// How high the sun stands, 0 to 90 degrees.
    pub height: f64,
    /// The sun's strength, 0 to 10.
    pub strength: f64,
    /// The size of the sun in the sky, 0 to 1.
    pub softness: f64,
    /// The sky's strength, 0 to 4.
    pub sky: f64,
    /// Stops of exposure, typed: -4 to 4.
    pub exposure: String,
    pub lamps: Vec<LampBox>,
}

impl Default for LightUi {
    fn default() -> Self {
        LightUi {
            preset: 0,
            direction: 200.0,
            height: 50.0,
            strength: 1.0,
            softness: 0.15,
            sky: 1.0,
            exposure: "0".into(),
            lamps: Vec::new(),
        }
    }
}

/// A number typed in a box, with the commas of some keyboards taken for points.
fn number(what: &str, text: &str, lo: f64, hi: f64, unit: &str) -> Result<f64, String> {
    let t = text.trim().replace(',', ".");
    match t.parse::<f64>() {
        Ok(v) if v.is_finite() && (lo..=hi).contains(&v) => Ok(v),
        Ok(_) => Err(format!(
            "{what} must be from {lo} to {hi}{unit}, not `{}`.",
            text.trim()
        )),
        Err(_) => Err(format!(
            "{what} must be a number from {lo} to {hi}{unit}, not `{}`.",
            text.trim()
        )),
    }
}

impl LightUi {
    /// The `lighting` argument of the commands, or what is wrong in the boxes. Only Custom has
    /// boxes: a preset is sent by its name alone.
    pub fn lighting(&self) -> Result<Value, String> {
        let (_, word) = PRESETS[self.preset.min(PRESETS.len() - 1)];
        if word != "custom" {
            return Ok(json!({"preset": word}));
        }
        let exposure = number("Exposure", &self.exposure, -4.0, 4.0, " stops")?;
        let mut lamps = Vec::new();
        for (i, l) in self.lamps.iter().enumerate() {
            let n = i + 1;
            let at = |name: &str, t: &str| {
                number(&format!("Light {n} {name}"), t, -1e6, 1e6, " millimetres")
            };
            lamps.push(json!({
                "kind": "point",
                "position": [at("x", &l.x)?, at("y", &l.y)?, at("z", &l.z)?],
                "intensity": number(&format!("Light {n} strength"), &l.strength, 0.0, 100.0, "")?,
            }));
        }
        Ok(json!({
            "preset": "custom",
            "sun": {
                "azimuth_deg": self.direction,
                "elevation_deg": self.height,
                "intensity": self.strength,
                "softness": self.softness,
            },
            "sky_intensity": self.sky,
            "exposure": exposure,
            "lights": lamps,
        }))
    }
}

/// A slider with a name for the screen reader and a tip, and the value beside it. `true` when
/// the person moved it.
fn slider(
    ui: &mut egui::Ui,
    label: &str,
    key: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    shown: impl Fn(f64) -> String,
) -> bool {
    ui.label(label);
    let before = *value;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::Slider::new(value, range)
                .show_value(false)
                .step_by(step),
        );
        let v = *value;
        r.widget_info(|| WidgetInfo::slider(true, v, label));
        crate::tips::on(r, key, label, None);
        ui.label(shown(*value));
    });
    ui.end_row();
    (*value - before).abs() > 1e-9
}

impl Shell {
    /// Whether what the Light group says can be sent; if not, the status says what is wrong.
    pub fn light_ok(&mut self) -> bool {
        match self.picture_ui.light.lighting() {
            Ok(_) => true,
            Err(e) => {
                self.status = format!("Render: {e}");
                false
            }
        }
    }

    /// Where a new lamp goes: above and in front of the model, or a place that always works.
    fn new_lamp(&self) -> LampBox {
        let at = self.docs.get(self.active).and_then(|d| d.bounds).map_or(
            [0.0, -100.0, 150.0],
            |(lo, hi)| {
                let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
                let d = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
                [c[0] - 0.5 * d, c[1] - 0.7 * d, c[2] + 0.9 * d]
            },
        );
        let f = |v: f64| format!("{}", (v * 10.0).round() / 10.0);
        LampBox {
            x: f(at[0]),
            y: f(at[1]),
            z: f(at[2]),
            strength: "1".into(),
        }
    }

    /// The Light group.
    pub fn light_section(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.label(RichText::new("Light").strong());
        let s = &mut self.picture_ui.light;
        egui::Grid::new("render_light")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Lighting");
                let r = egui::ComboBox::from_id_salt("render_lighting")
                    .selected_text(PRESETS[s.preset.min(PRESETS.len() - 1)].0)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in PRESETS.iter().enumerate() {
                            ui.selectable_value(&mut s.preset, i, *name);
                        }
                    });
                r.response
                    .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Lighting"));
                crate::tips::on(r.response, "render:Lighting", "Lighting", None);
                ui.end_row();
                if s.preset != CUSTOM {
                    return;
                }
                slider(
                    ui,
                    "Sun direction",
                    "render:Sun direction",
                    &mut s.direction,
                    0.0..=360.0,
                    1.0,
                    |v| format!("{v:.0}°"),
                );
                slider(
                    ui,
                    "Sun height",
                    "render:Sun height",
                    &mut s.height,
                    0.0..=90.0,
                    1.0,
                    |v| format!("{v:.0}°"),
                );
                slider(
                    ui,
                    "Sun strength",
                    "render:Sun strength",
                    &mut s.strength,
                    0.0..=10.0,
                    0.1,
                    |v| format!("{v:.1}"),
                );
                slider(
                    ui,
                    "Sun softness",
                    "render:Sun softness",
                    &mut s.softness,
                    0.0..=1.0,
                    0.05,
                    |v| format!("{:.0}%", v * 100.0),
                );
                slider(
                    ui,
                    "Sky strength",
                    "render:Sky strength",
                    &mut s.sky,
                    0.0..=4.0,
                    0.05,
                    |v| format!("{v:.2}"),
                );
                ui.label("Exposure");
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut s.exposure).desired_width(60.0));
                    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Exposure"));
                    crate::tips::on(r, "render:Exposure", "Exposure", None);
                    ui.label("stops (-4 to 4)");
                });
                ui.end_row();
            });
        if self.picture_ui.light.preset != CUSTOM {
            return;
        }
        // the lamps
        let mut remove = None;
        let lamps = self.picture_ui.light.lamps.len();
        for i in 0..lamps {
            let n = i + 1;
            ui.horizontal(|ui| {
                ui.label(format!("Light {n}"));
                let l = &mut self.picture_ui.light.lamps[i];
                for (axis, text) in [("x", &mut l.x), ("y", &mut l.y), ("z", &mut l.z)] {
                    ui.label(axis);
                    let name = format!("Light {n} {axis}");
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(52.0));
                    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, &name));
                    crate::tips::on(r, "render:Light position", &name, None);
                }
                ui.label("strength");
                let name = format!("Light {n} strength");
                let r = ui.add(egui::TextEdit::singleline(&mut l.strength).desired_width(40.0));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, &name));
                crate::tips::on(r, "render:Light strength", &name, None);
                let b = ui.button("Remove light");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove light"));
                if crate::tips::on(b, "render:Remove light", "Remove light", None).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.picture_ui.light.lamps.remove(i);
        }
        let room = self.picture_ui.light.lamps.len() < MAX_LAMPS;
        ui.horizontal(|ui| {
            let b = ui.add_enabled(room, egui::Button::new("Add light"));
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, room, "Add light"));
            let why = (!room).then_some("There can be at most 4 lights.");
            if crate::tips::on(b, "render:Add light", "Add light", why).clicked() {
                let lamp = self.new_lamp();
                self.picture_ui.light.lamps.push(lamp);
            }
            if !room {
                ui.label(RichText::new("Up to 4 lights.").weak());
            }
        });
        if let Err(e) = self.picture_ui.light.lighting() {
            ui.label(RichText::new(e).color(Color32::from_rgb(220, 80, 70)));
        }
    }
}

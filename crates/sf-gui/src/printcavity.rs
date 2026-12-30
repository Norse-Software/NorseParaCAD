//! The cavity panels of the Supports window (F16.10k, experimental): for each cavity kind that is
//! switched on, every number of the engine as a field (apply on Enter or when the field loses
//! focus, sent as `print.cavity_set`), the recommended range as a hint beside it, the engine's warnings
//! (amber) and refusals (red) under it, one answer line (what was cut, how much of the
//! cross-section is left), and a button that goes back to defaults.
//!
//! Also "Show cuts": the printed object drawn cut open (a section across Z with the cut face in
//! a light colour, so the cavities are dark gaps in it) or see-through with the cavity solids
//! drawn inside it (x-ray). The picture is made in `printview.rs` from `print.region_preview`.
//! Nothing is worked out here: the numbers and the cuts are the engine's.

use std::collections::HashMap;

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::printview::CutsMode;

/// A number of a cavity: kind, the engine's name, what the window shows, the tooltip key.
pub const FIELDS: &[(&str, &str, &str, &str)] = &[
    (
        "checkerboard",
        "slit_width",
        "Slit width",
        "print:Slit width",
    ),
    ("checkerboard", "height", "Slit height", "print:Slit height"),
    (
        "checkerboard",
        "start_z",
        "Start height",
        "print:Slit start height",
    ),
    ("checkerboard", "pitch", "Square size", "print:Square size"),
    (
        "checkerboard",
        "wall",
        "Wall kept",
        "print:Checkerboard wall",
    ),
    (
        "stress_breakers",
        "diameter",
        "Diameter",
        "print:Breaker diameter",
    ),
    ("stress_breakers", "count", "Count", "print:Breaker count"),
    (
        "stress_breakers",
        "bottom_margin",
        "Bottom margin",
        "print:Breaker bottom margin",
    ),
    (
        "stress_breakers",
        "top_margin",
        "Top margin",
        "print:Breaker top margin",
    ),
    ("stress_breakers", "wall", "Wall kept", "print:Breaker wall"),
    ("corrugated", "depth", "Groove depth", "print:Groove depth"),
    ("corrugated", "width", "Groove width", "print:Groove width"),
    ("corrugated", "pitch", "Groove pitch", "print:Groove pitch"),
    (
        "corrugated",
        "min_length",
        "Shortest wall",
        "print:Groove shortest wall",
    ),
    (
        "corrugated",
        "end_margin",
        "End margin",
        "print:Groove end margin",
    ),
    (
        "corrugated",
        "start_z",
        "Start height",
        "print:Groove start height",
    ),
    (
        "corrugated",
        "top_margin",
        "Top margin",
        "print:Groove top margin",
    ),
    ("corrugated", "wall", "Wall kept", "print:Groove wall"),
];

/// The sides a groove can go on: the word the command takes and what the window shows.
pub const SIDES: [(&str, &str); 3] = [
    ("outside", "Outside"),
    ("inside", "Inside"),
    ("both", "Both"),
];

/// What the answer line calls one cut.
fn noun(kind: &str, n: usize) -> &'static str {
    match (kind, n == 1) {
        ("checkerboard", true) => "slit line",
        ("checkerboard", false) => "slit lines",
        ("stress_breakers", true) => "cylinder",
        ("stress_breakers", false) => "cylinders",
        (_, true) => "groove",
        (_, false) => "grooves",
    }
}

/// The cross-section under this share at the weakest layer is a warning (the engine's `WARN_BELOW`).
const WARN_BELOW: f64 = 0.8;

/// A refused change: what was typed and what the engine said.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub kind: String,
    pub field: String,
    pub message: String,
}

/// What the cavity panels and the cut view hold.
#[derive(Default)]
pub struct CavityUi {
    /// The result of the last `print.cavity_*` answer (the options and what they came to).
    pub answer: Option<Value>,
    /// The warnings of that answer (outside the recommended ranges, said again).
    pub warnings: Vec<String>,
    pub refused: Option<Refused>,
    /// Numbers being changed in the window and not sent yet: (kind, field) to value.
    pub edits: HashMap<(String, String), f64>,
    /// The positions text of the stress breakers while it is edited.
    pub texts: HashMap<String, String>,
    /// The change that was sent last: (kind, field), to tell which field a refusal belongs to.
    pub pending: Option<(String, String)>,
    /// Numbers sent and not answered yet (a field says it is done on two frames running).
    pub sent: HashMap<(String, String), f64>,
    /// How many of the next `print.get` answers do not need a new `print.cavity_list` (the
    /// answer of a change has the numbers already).
    pub skip_list: u32,
    /// Show cuts: on, x-ray instead of a section, the section's height over the plate.
    pub cuts_on: bool,
    pub xray: bool,
    pub z: Option<f64>,
    /// How many cavity answers came back, for tests.
    pub answers: u64,
}

/// A number with no trailing zeros.
fn nice(x: f64) -> String {
    let t = format!("{x:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl CavityUi {
    /// The enabled cavity options of the last `print.get` of this kind: the first body's.
    fn option<'a>(state: Option<&'a Value>, kind: &str) -> Option<&'a Value> {
        state?["cavities"]
            .as_array()?
            .iter()
            .find(|c| c["type"] == json!(kind) && c["enabled"] == json!(true))
    }

    /// What the last answer says of one kind, over all bodies: (reports of this kind).
    fn reports(&self, kind: &str) -> Vec<&Value> {
        self.answer
            .as_ref()
            .and_then(|a| a["worked_out"].as_array())
            .into_iter()
            .flatten()
            .flat_map(|b| b["cavities"].as_array().into_iter().flatten())
            .filter(|c| c["type"] == json!(kind))
            .collect()
    }

    /// The weakest share of the cross-section left over the bodies: (fraction, height).
    fn strength(&self) -> Option<(f64, f64)> {
        self.answer.as_ref()?["worked_out"]
            .as_array()?
            .iter()
            .filter_map(|b| {
                let s = &b["strength"];
                Some((
                    s["remaining_fraction"].as_f64()?,
                    s["weakest_z_mm"].as_f64().unwrap_or(0.0),
                ))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Where the section starts: the middle of the checkerboard's slits, else of the first
    /// cavity that was made, else 0.75 mm.
    pub fn default_z(&self) -> f64 {
        let band = |kind: &str| {
            self.reports(kind).into_iter().find_map(|r| {
                let b = &r["band_mm"];
                Some(0.5 * (b[0].as_f64()? + b[1].as_f64()?))
            })
        };
        band("checkerboard")
            .or_else(|| band("stress_breakers"))
            .or_else(|| band("corrugated"))
            .unwrap_or(0.75)
    }

    /// The view the window asks for now (`None`: the plain body).
    pub fn mode(&self, any_enabled: bool) -> Option<CutsMode> {
        if !self.cuts_on || !any_enabled {
            return None;
        }
        Some(if self.xray {
            CutsMode::Xray
        } else {
            CutsMode::Section(self.z.unwrap_or_else(|| self.default_z()))
        })
    }
}

/// The names of the numbers a warning says are outside the recommended range (`` `name` 0.9 is outside ... ``).
fn named(text: &str) -> Option<&str> {
    let a = text.find('`')? + 1;
    let b = text[a..].find('`')? + a;
    Some(&text[a..b])
}

fn hint(opt: &Value, name: &str) -> String {
    let l = &opt["limits"][name];
    let (Some(min), Some(max)) = (l["min"].as_f64(), l["max"].as_f64()) else {
        return String::new();
    };
    match (l["recommended"][0].as_f64(), l["recommended"][1].as_f64()) {
        (Some(lo), Some(hi)) if (hi - lo).abs() < 1e-9 => {
            format!(
                "Recommended {}; limits {} to {}",
                nice(lo),
                nice(min),
                nice(max)
            )
        }
        (Some(lo), Some(hi)) => format!(
            "Recommended {} to {}; limits {} to {}",
            nice(lo),
            nice(hi),
            nice(min),
            nice(max)
        ),
        _ => format!("limits {} to {}", nice(min), nice(max)),
    }
}

/// What a click on Reset sends for one body: every number of the kind at the default, the side
/// outside, the positions an even pattern.
pub fn defaults_args(opt: &Value, kind: &str) -> Value {
    let mut v = json!({"type": kind});
    for (name, l) in opt["limits"].as_object().into_iter().flatten() {
        if let Some(d) = l["default"].as_f64() {
            v[name.as_str()] = json!(if name == "count" { d.round() } else { d });
        }
    }
    match kind {
        "stress_breakers" => v["positions"] = json!([]),
        "corrugated" => v["side"] = json!("outside"),
        _ => {}
    }
    v
}

/// "x y; x y" as positions.
fn parse_positions(text: &str) -> Option<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for part in text.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let nums: Vec<f64> = part
            .split([',', ' '])
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<f64>())
            .collect::<Result<_, _>>()
            .ok()?;
        if nums.len() != 2 {
            return None;
        }
        out.push([nums[0], nums[1]]);
    }
    Some(out)
}

fn positions_text(o: &Value) -> String {
    o["positions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            format!(
                "{} {}",
                nice(p[0].as_f64().unwrap_or(0.0)),
                nice(p[1].as_f64().unwrap_or(0.0))
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Draw the panels of the kinds that are on. `kinds`: (name for a screen reader, shown, kind).
/// What to send goes into `send`.
pub fn panels(
    ui: &mut egui::Ui,
    c: &mut CavityUi,
    state: Option<&Value>,
    bodies: &[String],
    kinds: &[(&str, &str, &str)],
    send: &mut Vec<(&'static str, Value)>,
) {
    for (_, shown, kind) in kinds {
        let Some(opt) = CavityUi::option(state, kind) else {
            continue;
        };
        let opt = opt.clone();
        let has = |b: &String| {
            state.is_some_and(|s| {
                s["cavities"].as_array().is_some_and(|a| {
                    a.iter()
                        .any(|x| x["body"] == json!(b) && x["type"] == json!(kind))
                })
            })
        };
        let apply =
            |c: &mut CavityUi, send: &mut Vec<(&'static str, Value)>, field: &str, v: Value| {
                for b in bodies.iter().filter(|b| has(b)) {
                    let mut args = json!({"body": b, "type": kind});
                    args[field] = v.clone();
                    send.push(("print.cavity_set", args));
                }
                c.pending = Some(((*kind).to_owned(), field.to_owned()));
            };
        ui.add_space(4.0);
        ui.separator();
        ui.label(RichText::new(format!("{shown} (experimental)")).strong());
        let warn_names: Vec<String> = c
            .reports(kind)
            .iter()
            .flat_map(|r| {
                r["outside_recommended_range"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .filter_map(|w| w.as_str().map(str::to_owned))
            .collect();
        for (k, name, label, key) in FIELDS.iter().filter(|f| f.0 == *kind) {
            let _ = k;
            let now = opt["sizes"][*name].as_f64().unwrap_or(0.0);
            let mut v = *c
                .edits
                .get(&((*kind).to_owned(), (*name).to_owned()))
                .unwrap_or(&now);
            ui.horizontal_wrapped(|ui| {
                ui.add_sized([100.0, 18.0], egui::Label::new(*label));
                let speed = if *name == "count" { 1.0 } else { 0.05 };
                let r = ui.add(
                    egui::DragValue::new(&mut v)
                        .range(0.0..=100_000.0)
                        .speed(speed),
                );
                let a11y = format!("{shown} {}", label.to_lowercase());
                r.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, a11y.clone()));
                let r = crate::tips::on(r, key, label, None);
                ui.label(RichText::new(hint(&opt, name)).weak().small());
                if r.changed() {
                    c.edits.insert(((*kind).to_owned(), (*name).to_owned()), v);
                }
                let done = r.drag_stopped()
                    || r.lost_focus()
                    || (r.changed() && !r.dragged() && !r.has_focus());
                let key = ((*kind).to_owned(), (*name).to_owned());
                if done && (v - now).abs() > 1e-9 && c.sent.get(&key) != Some(&v) {
                    c.sent.insert(key, v);
                    let val = if *name == "count" {
                        json!(v.round() as u64)
                    } else {
                        json!(v)
                    };
                    apply(c, send, name, val);
                }
            });
            // outside the recommended range: allowed, said
            for w in warn_names.iter().filter(|w| named(w) == Some(*name)) {
                ui.label(
                    RichText::new(w)
                        .color(crate::theme::tokens_of(ui).warning)
                        .small(),
                );
            }
            if let Some(r) = c
                .refused
                .as_ref()
                .filter(|r| r.kind == *kind && r.field == *name)
            {
                ui.label(
                    RichText::new(format!("Refused, nothing changed: {}", r.message))
                        .color(crate::theme::tokens_of(ui).danger)
                        .small(),
                );
            }
        }
        if *kind == "corrugated" {
            ui.horizontal_wrapped(|ui| {
                ui.add_sized([100.0, 18.0], egui::Label::new("Side"));
                let now = opt["side"].as_str().unwrap_or("outside").to_owned();
                let mut pick = now.clone();
                let text = SIDES.iter().find(|s| s.0 == now).map_or("Outside", |s| s.1);
                let combo = egui::ComboBox::from_id_salt("groove side")
                    .selected_text(text)
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        for (w, l) in SIDES {
                            ui.selectable_value(&mut pick, w.to_owned(), l);
                        }
                    });
                combo
                    .response
                    .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Groove side"));
                crate::tips::on(combo.response, "print:Groove side", "Side", None);
                if pick != now {
                    apply(c, send, "side", json!(pick));
                }
            });
        }
        if *kind == "stress_breakers" {
            ui.horizontal_wrapped(|ui| {
                ui.add_sized([100.0, 18.0], egui::Label::new("Positions"));
                let now = positions_text(&opt);
                let t = c.texts.entry((*kind).to_owned()).or_insert_with(|| now.clone());
                let r = ui.add(
                    egui::TextEdit::singleline(t)
                        .desired_width(150.0)
                        .hint_text("even pattern"),
                );
                r.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Breaker positions")
                });
                crate::tips::on(r.clone(), "print:Breaker positions", "Positions", None);
                ui.label(RichText::new("x y; x y from the middle").weak().small());
                if r.lost_focus() && *t != now {
                    match parse_positions(t) {
                        Some(p) => apply(c, send, "positions", json!(p)),
                        None => {
                            c.refused = Some(Refused {
                                kind: (*kind).to_owned(),
                                field: "positions".to_owned(),
                                message: "write the places as `x y; x y` (mm from the middle of the footprint)".to_owned(),
                            });
                        }
                    }
                }
            });
            if let Some(r) = c
                .refused
                .as_ref()
                .filter(|r| r.kind == *kind && r.field == "positions")
            {
                ui.label(
                    RichText::new(format!("Refused, nothing changed: {}", r.message))
                        .color(crate::theme::tokens_of(ui).danger)
                        .small(),
                );
            }
        }
        // the answer: what was cut, what is left
        let reports = c.reports(kind);
        if reports.is_empty() {
            ui.label(RichText::new("Not worked out yet.").weak().small());
        } else {
            let made: Vec<&&Value> = reports
                .iter()
                .filter(|r| r["applied"] == json!(true))
                .collect();
            let removed: f64 = made.iter().filter_map(|r| r["removed_mm3"].as_f64()).sum();
            let count: u64 = made.iter().filter_map(|r| r["count"].as_u64()).sum();
            if made.is_empty() {
                let why = reports
                    .iter()
                    .find_map(|r| r["problem"].as_str().or_else(|| r["notes"][0].as_str()))
                    .unwrap_or("nothing to cut");
                ui.label(
                    RichText::new(format!("Nothing was cut: {why}"))
                        .color(crate::theme::tokens_of(ui).warning)
                        .small(),
                );
            } else {
                let mut line = format!(
                    "Removed {} mm3 in {count} {}.",
                    nice(removed),
                    noun(kind, count as usize)
                );
                let mut low = false;
                if let Some((f, z)) = c.strength() {
                    line.push_str(&format!(
                        " Weakest layer (all cavities): {:.1} % of the cross-section left, {} mm over the bottom.",
                        f * 100.0,
                        nice(z)
                    ));
                    low = f < WARN_BELOW;
                }
                let t = RichText::new(line).small();
                ui.label(if low {
                    t.color(crate::theme::tokens_of(ui).warning)
                } else {
                    t
                });
                for r in &made {
                    for n in r["notes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        ui.label(RichText::new(n).weak().small());
                    }
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            let b = ui.button("Reset to defaults");
            b.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    true,
                    format!("Reset {shown} to defaults"),
                )
            });
            if crate::tips::on(b, "print:Reset cavity", "Reset to defaults", None).clicked() {
                for b in bodies.iter().filter(|b| has(b)) {
                    let mut args = defaults_args(&opt, kind);
                    args["body"] = json!(b);
                    send.push(("print.cavity_set", args));
                }
                c.edits.retain(|(k, _), _| k != kind);
                c.sent.clear();
                c.texts.remove(*kind);
                c.refused = None;
                c.pending = None;
            }
        });
    }
}

/// "Show cuts": the choice of view. `top`: the highest point of what is drawn, mm.
/// `any`: some cavity is switched on. Returns true when the picture needs the plate and its parts
/// asked for again (the switch was turned on, or x-ray was chosen).
pub fn cuts_controls(ui: &mut egui::Ui, c: &mut CavityUi, any: bool, top: f64) -> bool {
    let mut ask = false;
    ui.add_space(4.0);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        let mut on = c.cuts_on && any;
        let r =
            crate::theme::paint::check_enabled(ui, any, egui::Checkbox::new(&mut on, "Show cuts"));
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, any, on, "Show cuts"));
        let why = (!any).then_some("Switch a cavity on first");
        crate::tips::on(r, "print:Show cuts", "Show cuts", why);
        if on != c.cuts_on {
            c.cuts_on = on;
            ask = on;
        }
        if c.cuts_on && any {
            let before = c.xray;
            for (x, label) in [(false, "Section"), (true, "X-ray")] {
                let r = ui.radio_value(&mut c.xray, x, label);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::RadioButton, true, c.xray == x, label)
                });
                crate::tips::on(r, "print:Cuts mode", label, None);
            }
            if c.xray != before && c.xray {
                ask = true;
            }
        }
    });
    if c.cuts_on && any && !c.xray {
        let mut z = c.z.unwrap_or_else(|| c.default_z());
        let r = crate::theme::paint::slider(
            ui,
            egui::Slider::new(&mut z, 0.0..=top.max(1.0))
                .text("Section height")
                .fixed_decimals(2),
        );
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Section height"));
        crate::tips::on(r, "print:Section height", "Section height", None);
        if (z - c.z.unwrap_or_else(|| c.default_z())).abs() > 1e-9 {
            c.z = Some(z);
        }
    }
    if c.cuts_on && any {
        ui.label(
            RichText::new(if c.xray {
                "X-ray: the body is see-through; the cuts are the solid cyan shapes."
            } else {
                "Section: the cut face is light; the cavities are the dark gaps in it."
            })
            .weak()
            .small(),
        );
    }
    ask
}

impl crate::shell::Shell {
    /// The answer of a `print.cavity_*` command that worked: the options and what they came to.
    pub(crate) fn print_cavity_answered(&mut self, name: &str, result: &Value) {
        let c = &mut self.print.support.cavity;
        c.answers += 1;
        c.answer = Some(result["result"].clone());
        c.warnings = result["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w.as_str().map(str::to_owned))
            .collect();
        c.refused = None;
        c.sent.clear();
        c.edits.clear();
        c.texts.clear();
        if name != "print.cavity_list" {
            // the print.get this answer is followed by does not need a list of its own
            c.skip_list = 1;
        }
        self.print_cuts_apply(false);
    }

    /// A `print.cavity_*` command was refused: say so under the field that was changed; the
    /// recipe is as it was.
    pub(crate) fn print_cavity_refused(&mut self, result: &Value) {
        let c = &mut self.print.support.cavity;
        c.answers += 1;
        let message = result["error"]["message"]
            .as_str()
            .unwrap_or("The cavity command did not work.")
            .to_owned();
        c.sent.clear();
        let (kind, field) = c.pending.take().unwrap_or_default();
        c.edits.remove(&(kind.clone(), field.clone()));
        c.texts.remove(&kind);
        c.refused = Some(Refused {
            kind,
            field,
            message,
        });
    }

    /// A `print.get` came back: the numbers of the cavities that are on are asked for again,
    /// unless the answer of a change that was just made has them.
    pub(crate) fn print_cavity_refresh(&mut self, any_on: bool) {
        let c = &mut self.print.support.cavity;
        if !any_on {
            c.answer = None;
            c.skip_list = 0;
            // no cavity, no cut view: it does not come back by itself with the next cavity
            c.cuts_on = false;
            return;
        }
        if c.skip_list > 0 {
            c.skip_list -= 1;
            return;
        }
        if self.print.support.open {
            self.print_send("print.cavity_list", json!({}));
        }
    }

    /// Make the 3D view show what Show cuts asks for. `ask`: the plate and its parts are asked
    /// for (the switch was just turned on, or x-ray chosen).
    pub(crate) fn print_cuts_apply(&mut self, ask: bool) {
        let any = self
            .print
            .state
            .as_ref()
            .and_then(|s| s["cavities"].as_array())
            .is_some_and(|a| a.iter().any(|x| x["enabled"] == json!(true)));
        let mode = self.print.support.cavity.mode(any);
        if ask {
            self.print.colour.on_plate = true;
            self.print_send("print.get", json!({}));
        }
        if let Some(d) = self.docs.get_mut(self.active) {
            d.set_print_cuts(mode);
        }
    }
}

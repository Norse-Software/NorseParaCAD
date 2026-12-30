//! The Mass Properties window: mass, material, density, volume, area, centre of mass and inertia
//! of the part or assembly in front, or of the components selected in an assembly, in the
//! document's units, with Copy as text. Nothing is worked out here: the rows and the text are
//! those of `part.mass_properties` and `assembly.mass_properties`, the same an agent gets. The
//! window asks again when the model, the units or the selection changes.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::docs::Kind;
use crate::shell::Shell;

/// The title of the window and the name of its ribbon button.
pub const TITLE: &str = "Mass Properties";

/// The window's id.
pub const WINDOW: &str = "mass-window";

/// The tip keys of the window's own controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 3] = ["mass:Copy", "mass:Close", "mass:Selected"];

const WIDTH: f32 = 460.0;
const WINDOW_GUESS: f32 = 560.0;

/// What an answer is for: the document, its picture's count, its units and what is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    doc: String,
    scene: u64,
    units: String,
    components: Option<Vec<String>>,
}

/// The state of the window.
#[derive(Debug, Clone, Default)]
pub struct MassUi {
    pub open: bool,
    /// Weigh the selected components only (an assembly).
    pub selected_only: bool,
    /// The last answer (the command's `result`).
    pub result: Option<Value>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    asked: Option<Asked>,
    /// Answers received, for tests.
    pub answers: u64,
    pub window_rect: Option<egui::Rect>,
}

impl Shell {
    pub fn mass_open(&mut self) {
        self.mass = MassUi {
            open: true,
            answers: self.mass.answers,
            ..MassUi::default()
        };
    }

    pub fn mass_close(&mut self) {
        self.mass.open = false;
    }

    /// The components selected in an assembly (in the view, else in the list).
    fn mass_selection(&self) -> Vec<String> {
        let Some(d) = self.docs.get(self.active) else {
            return Vec::new();
        };
        let Some(info) = &d.assembly else {
            return Vec::new();
        };
        let mut names: Vec<String> = d
            .selected_set()
            .iter()
            .filter_map(|s| d.body(s.0).map(|b| b.name.clone()))
            .filter(|n| info.components.iter().any(|c| &c.name == n))
            .collect();
        if names.is_empty() {
            names.extend(self.selected_component().map(|c| c.name.clone()));
        }
        names.sort();
        names.dedup();
        names
    }

    /// The document in front, when it can be weighed.
    fn mass_subject(&self) -> Option<(String, u64, String, Kind)> {
        if self.home || self.live.is_none() {
            return None;
        }
        let d = self.docs.get(self.active).filter(|d| d.session)?;
        let kind = d.kind;
        matches!(kind, Kind::Part | Kind::Assembly)
            .then(|| d.id.clone())
            .flatten()
            .map(|id| (id, d.scene_gen, d.system().key(), kind))
    }

    /// An answer of a mass properties command. True when it was one.
    pub fn mass_answered(&mut self, name: &str, result: &Value) -> bool {
        if !matches!(name, "part.mass_properties" | "assembly.mass_properties") {
            return false;
        }
        self.mass.answers += 1;
        self.mass.warnings = result["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w.as_str().map(str::to_owned))
            .collect();
        if result["ok"] == json!(true) {
            let r = &result["result"];
            self.status = format!(
                "Mass Properties: volume {:.0} mm\u{b3}, mass {:.1} g",
                r["volume_mm3"].as_f64().unwrap_or(0.0),
                r["mass_g"].as_f64().unwrap_or(0.0)
            );
            self.mass.result = Some(r.clone());
            self.mass.error = None;
        } else {
            let e = result["error"]["message"]
                .as_str()
                .unwrap_or("The mass could not be worked out.");
            self.status = format!("Mass Properties: {e}");
            self.mass.result = None;
            self.mass.error = Some(e.to_owned());
        }
        true
    }

    /// The window. It follows the document in front.
    pub fn mass_ui(&mut self, ctx: &egui::Context) {
        if !self.mass.open {
            self.mass.window_rect = None;
            return;
        }
        let subject = self.mass_subject();
        let selection = self.mass_selection();
        let assembly = matches!(&subject, Some((_, _, _, Kind::Assembly)));
        if selection.is_empty() || !assembly {
            self.mass.selected_only = false;
        }
        match &subject {
            Some((doc, scene, units, kind)) => {
                let want = Asked {
                    doc: doc.clone(),
                    scene: *scene,
                    units: units.clone(),
                    components: self.mass.selected_only.then(|| selection.clone()),
                };
                if self.mass.asked.as_ref() != Some(&want)
                    && let Some(l) = &self.live
                {
                    let mut args = json!({"doc": want.doc});
                    let command = if *kind == Kind::Assembly {
                        if let Some(c) = &want.components {
                            args["components"] = json!(c);
                        }
                        "assembly.mass_properties"
                    } else {
                        "part.mass_properties"
                    };
                    l.command(command, args);
                    self.mass.asked = Some(want);
                }
            }
            None => {
                self.mass.asked = None;
                self.mass.result = None;
                self.mass.warnings.clear();
                self.mass.error = Some("Open a part or an assembly to weigh it.".into());
            }
        }

        let mut close = false;
        let keep = self.view_window_keep();
        let opening = self.mass.window_rect.is_none();
        let guess = self
            .mass
            .window_rect
            .map_or(WINDOW_GUESS, |r| r.height())
            .min(keep.height());
        let (window, _) = self.at_view_right_fitting(
            ctx,
            egui::Window::new(TITLE),
            egui::Id::new(WINDOW),
            guess,
            opening,
        );
        let window = window.resizable(false).default_width(WIDTH);
        let purpose = crate::dialogshell::purpose_of(TITLE).filter(|_| keep.height() >= 420.0);
        let head = crate::dialogshell::Head::new(TITLE).purpose(purpose);
        let s = &mut self.mass;
        let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW), window, &head, |ui| {
            ui.set_width(WIDTH);
            let line = ui.spacing().interact_size.y;
            let gap = ui.spacing().item_spacing.y;
            let below = crate::dialogshell::footer_height(ui)
                + ui.spacing().window_margin.sum().y
                + 2.0 * crate::theme::stroke::HAIRLINE
                + gap;
            let room =
                (keep.height() - crate::dialogshell::title_height(ui, purpose.is_some()) - below)
                    .max(3.0 * line);
            egui::ScrollArea::vertical()
                .id_salt("mass-window-scroll")
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(WIDTH - ui.spacing().scroll.allocated_width());
                    let k = crate::theme::tokens_of(ui);
                    if assembly {
                        let can = !selection.is_empty();
                        let label = "Selected components only";
                        let r = crate::theme::paint::check_enabled(
                            ui,
                            can,
                            egui::Checkbox::new(&mut s.selected_only, label),
                        );
                        let on = s.selected_only;
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::Checkbox, can, on, label)
                        });
                        crate::tips::on(
                            r,
                            "mass:Selected",
                            label,
                            (!can).then_some("Select a component in the view or the list first."),
                        );
                    }
                    for w in &s.warnings {
                        labelled(ui, w, RichText::new(w.as_str()).color(k.warning));
                    }
                    if let Some(e) = &s.error {
                        labelled(ui, e, RichText::new(e.as_str()).color(k.danger));
                    }
                    let Some(r) = &s.result else {
                        return;
                    };
                    for row in r["display"]["rows"].as_array().into_iter().flatten() {
                        let (name, value) = (
                            row[0].as_str().unwrap_or_default(),
                            row[1].as_str().unwrap_or_default(),
                        );
                        ui.label(RichText::new(name).small().color(k.text_muted));
                        labelled(ui, &format!("{name}: {value}"), RichText::new(value));
                    }
                });
            crate::dialogshell::footer(ui, None, |ui| {
                let can = s.result.is_some();
                let copy = crate::dialogshell::primary_button(ui, "Copy as text", can);
                let why = (!can).then_some("There is nothing to copy yet.");
                if crate::tips::on(copy, "mass:Copy", "Copy as text", why).clicked()
                    && let Some(t) = s.result.as_ref().and_then(|r| r["text"].as_str())
                {
                    ui.ctx().copy_text(t.to_owned());
                }
                let b = ui.add(egui::Button::new("Close"));
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close"));
                if crate::tips::on(b, "mass:Close", "Close", None).clicked() {
                    close = true;
                }
            });
        });
        self.mass.window_rect = shown.rect;
        if close {
            self.mass_close();
        }
    }
}

/// A label with its text as its name, wrapped to the window.
fn labelled(ui: &mut egui::Ui, text: &str, rich: RichText) {
    let l = ui.add(egui::Label::new(rich).wrap());
    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
}

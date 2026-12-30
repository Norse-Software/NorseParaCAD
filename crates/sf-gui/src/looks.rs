//! What a part is made of and how it looks: the window that chooses the material, and the words
//! the quick-access bar shows for both. The material is a command on the session
//! (`part.set_material`), so the part, its mass and the file say the same as an agent would. The
//! Appearance window is in `surfaceui`.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::json;
use sf_core::materials::MATERIALS;

use crate::shell::Shell;

impl Shell {
    /// Is there a part in front that the session holds?
    pub(crate) fn looks_target(&self) -> Option<String> {
        if self.live.is_none() || self.home {
            return None;
        }
        let d = self.docs.get(self.active)?;
        (d.session && d.session_kind == Some(sf_core::model::DocKind::Part))
            .then(|| d.id.clone())
            .flatten()
    }

    /// What the quick-access bar says of the material of the part in front.
    pub fn material_words(&self) -> String {
        match self
            .docs
            .get(self.active)
            .filter(|d| d.session && !self.home && !d.material.is_empty())
        {
            Some(d) => format!("{}  {:.2} g/cm³", d.material, d.density),
            None => "Generic  1.00 g/cm³".to_owned(),
        }
    }

    /// And of its appearance.
    pub fn appearance_words(&self) -> String {
        // what the Appearance window last read of the whole part wins, when it is of this part
        if let Some(s) = self.surf.as_ref().filter(|s| {
            !self.home && self.docs.get(self.active).and_then(|d| d.id.as_deref()) == Some(&s.doc)
        }) && let Some((assigned, _)) = s.now(&crate::surfaceui::Spot::Part)
        {
            let said = assigned["appearance"]
                .as_str()
                .or(assigned["texture"].as_str())
                .map(str::to_owned)
                .or_else(|| {
                    assigned["colour"]
                        .as_array()
                        .filter(|c| c.len() == 3)
                        .map(|c| {
                            let n = |i: usize| c[i].as_u64().unwrap_or(0);
                            format!("#{:02x}{:02x}{:02x}", n(0), n(1), n(2))
                        })
                });
            if let Some(w) = said {
                return w;
            }
        }
        match self
            .docs
            .get(self.active)
            .filter(|d| d.session && !self.home)
        {
            Some(d) if !d.appearance.is_empty() => d.appearance.clone(),
            _ => "From the material".to_owned(),
        }
    }

    /// The window that chooses what the part is made of.
    pub fn material_ui(&mut self, ctx: &egui::Context) {
        if !self.material_open {
            return;
        }
        let mut open = true;
        let target = self.looks_target();
        let current = target
            .as_ref()
            .and_then(|_| self.docs.get(self.active))
            .map(|d| d.material.clone())
            .unwrap_or_default();
        let mut chosen: Option<(String, Option<f64>)> = None;
        let mut open_library = false;
        let head = crate::dialogshell::Head::new("Material")
            .purpose(crate::dialogshell::purpose_of("Material"))
            .closable();
        // (kept whole in a low window: at 125 and 150 % in 1280x720 it is taller than the view,
        // so the list gives up what the rest of the window needs: search, Materials..., own)
        let list_high = (self.centred_body_room(ctx) - 150.0).clamp(120.0, 300.0);
        let win = self
            .centred_fitting(
                ctx,
                egui::Window::new("Material"),
                egui::Id::new("Material"),
            )
            .default_width(320.0);
        let shown = crate::dialogshell::show(ctx, egui::Id::new("Material"), win, &head, |ui| {
            if target.is_none() {
                ui.label("Open a part to choose what it is made of.");
                return;
            }
            let f =
                ui.add(egui::TextEdit::singleline(&mut self.material_filter).hint_text("Search"));
            f.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Search materials"));
            let q = self.material_filter.to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(list_high)
                .show(ui, |ui| {
                    let mut category = "";
                    for m in MATERIALS.iter().filter(|m| {
                        q.is_empty()
                            || m.name.to_lowercase().contains(&q)
                            || m.category.to_lowercase().contains(&q)
                    }) {
                        if m.category != category {
                            category = m.category;
                            ui.label(RichText::new(category).weak());
                        }
                        let text = format!("{}   {:.2} g/cm³", m.name, m.density);
                        let r = ui.selectable_label(current == m.name, text.as_str());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                current == m.name,
                                format!("{} {:.2} g/cm³", m.name, m.density),
                            )
                        });
                        if r.clicked() {
                            chosen = Some((m.name.to_owned(), None));
                        }
                    }
                });
            let mut library = false;
            if crate::tips::button(
                ui,
                "Materials...",
                Some("Open the Materials window"),
                "Materials",
                None,
            )
            .clicked()
            {
                library = true;
            }
            if library {
                self.materials_open = true;
                open_library = true;
            }
            crate::dialogshell::section(ui, "Your own");
            ui.horizontal(|ui| {
                let n = ui.add(
                    egui::TextEdit::singleline(&mut self.custom_material.0)
                        .desired_width(120.0)
                        .hint_text("name"),
                );
                n.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Own material name")
                });
                let d = ui.add(
                    egui::TextEdit::singleline(&mut self.custom_material.1)
                        .desired_width(70.0)
                        .hint_text("g/cm³"),
                );
                d.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Own material density")
                });
                let density = self
                    .custom_material
                    .1
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|d| d.is_finite() && *d >= 0.0);
                let can = !self.custom_material.0.trim().is_empty() && density.is_some();
                let why = (!can).then_some("Type a name and a density first.");
                let name = Some("Use own material");
                if crate::tips::button(ui, "Use", name, "material:Use own", why).clicked() {
                    chosen = Some((self.custom_material.0.trim().to_owned(), density));
                }
            });
        });
        if shown.closed || open_library {
            open = false;
        }
        if let (Some((name, density)), Some(doc)) = (chosen, target) {
            let mut args = json!({"doc": doc, "material": name});
            if let Some(d) = density {
                args["density"] = json!(d);
            }
            if let Some(l) = &self.live {
                l.command("part.set_material", args);
            }
            self.status = format!("{name}...");
            open = false;
        }
        if !open {
            self.material_open = false;
        }
    }
}

//! The floating layout's top bar (phase 7): the wordmark, the ribbon tabs as a segmented control
//! (a well track, the chosen tab raised), the document tools (files, undo, the view, the selection
//! filter, the material and the appearance) and, at the right, the command search
//! (`cmdsearch.rs`) and the name of the document. When the window is too narrow for one row, the
//! document tools move to a second row under the tabs; the wordmark goes first.
//!
//! The tabs are the same controls as the classic layout's line tabs (a selectable label with the
//! tab's name and its `tab:` tip), so what finds a tab by its role and name finds it in both.
//!
//! Home shows only the ribbon groups that work without a document in the floating layout; a hero band across its top (`home_hero`) holds what
//! the classic Home has in its left panel: the wordmark, the version and the project, Quick start
//! and the four ways to begin (New Part the one primary). The tip line is at the foot of Home.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType, vec2};
use sf_core::model::DocKind;

use crate::icons::size;
use crate::ribbon;
use crate::shell::Shell;
use crate::theme::{self, radius, space};

/// The height of the top bar's row, in points.
pub const ROW: f32 = 30.0;

/// The inset of a tab inside the track.
const INSET: f32 = 2.0;

/// The ways to begin in Home's hero band, in their order (the primary one last).
const HERO_BUTTONS: [(&str, bool); 4] = [
    ("Open...", false),
    ("New Assembly", false),
    ("New CAM Sheet", false),
    ("New Part", true),
];

/// The room at each side of the name in a button of the hero band.
const HERO_PAD_X: f32 = space::LG;

/// Why the hero's buttons are grey in a window without a session.
const NO_SESSION: &str = "There is no session here: these documents are only to look at.";

impl Shell {
    /// The ribbon tabs as a segmented control. `tabs` are those of the document in front.
    pub fn topbar_tabs(&mut self, ui: &mut egui::Ui, tabs: &[&'static str]) {
        let t = theme::tokens_of(ui);
        let track = ui.painter().add(egui::Shape::Noop);
        let mut all = egui::Rect::NOTHING;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for i in ribbon::tab_order(tabs) {
                let name = tabs[i];
                if self.edition == ribbon::Edition::Basic && ribbon::tab_is_advanced(name) {
                    continue;
                }
                let selected = self.ribbon_tab == i;
                let font = egui::FontId::proportional(size::CAPTION);
                let w = ui
                    .painter()
                    .layout_no_wrap(name.to_owned(), font.clone(), Color32::WHITE)
                    .size()
                    .x
                    + 20.0;
                let (rect, r) = ui.allocate_exact_size(
                    egui::vec2(w, size::TAB_STRIP - 2.0),
                    egui::Sense::click(),
                );
                all = all.union(rect);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, name)
                });
                let knob = rect.shrink(INSET);
                if selected {
                    ui.painter().rect_filled(knob, radius::SM, t.raised);
                    ui.painter().rect_stroke(
                        knob,
                        radius::SM,
                        egui::Stroke::new(theme::stroke::HAIRLINE, t.pearl),
                        egui::StrokeKind::Inside,
                    );
                } else if r.hovered() {
                    ui.painter().rect_filled(knob, radius::SM, t.hover);
                }
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    name,
                    font,
                    if selected || r.hovered() {
                        t.text_strong
                    } else {
                        t.text
                    },
                );
                let r = crate::tips::on(r, &format!("tab:{name}"), name, None);
                if r.clicked() {
                    crate::diagnostics::log(&format!("ribbon tab chosen: {name}"));
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(egui::Id::new("ribbon-tab-clicked"), true));
                    self.ribbon_tab = i;
                }
            }
        });
        if all.is_positive() {
            ui.painter()
                .set(track, egui::Shape::rect_filled(all, radius::MD, t.well));
        }
    }

    /// The document tools of the top bar: the files, undo and redo, the view, the selection
    /// filter, the material and the appearance (as icons: their names are in the tips).
    pub fn topbar_tools(&mut self, ui: &mut egui::Ui) {
        for (icon, name) in [("new", "New"), ("open", "Open"), ("save", "Save")] {
            if ribbon::icon_button(ui, &mut self.icons, icon, name, true).clicked() {
                self.run_command(name);
            }
        }
        ui.separator();
        let (can_undo, can_redo) = match &self.live {
            Some(l) => (!l.undo.is_empty(), !l.redo.is_empty()),
            None => (false, false),
        };
        if ribbon::icon_button(ui, &mut self.icons, "undo", "Undo", can_undo).clicked() {
            self.run_command("Undo");
        }
        if ribbon::icon_button(ui, &mut self.icons, "redo", "Redo", can_redo).clicked() {
            self.run_command("Redo");
        }
        ui.separator();
        for (icon, name) in [
            ("fit", "Fit"),
            ("iso", "Iso"),
            ("ortho", "Orthographic"),
            ("grid", "Grid"),
            ("measure", "Measure"),
            ("material", "Material"),
            ("appearance", "Appearance"),
        ] {
            let why = self.why_grey(name);
            if ribbon::icon_button_why(
                ui,
                &mut self.icons,
                icon,
                name,
                why.is_none(),
                why.as_deref(),
            )
            .clicked()
            {
                self.run_command(name);
            }
        }
        crate::selectmore::quick_controls(
            ui,
            &mut self.select_filter,
            &mut self.select_more.box_mode,
        );
    }

    /// Home's hero band in the floating layout, across the top of `full`, its content over `col`
    /// (the column of the main part under it): on the surface with a hairline under it, the
    /// wordmark with the version and the project at the left, and at the right Quick start and
    /// the four ways to begin (New Part last, the one primary). Its controls are those of the
    /// classic Home's left panel (the same names and `home:` tips). When the column is too narrow
    /// for one row, the buttons go to a second row. Gives the height it took.
    pub fn home_hero(&mut self, ui: &mut egui::Ui, full: egui::Rect, col: egui::Rangef) -> f32 {
        let t = theme::tokens_of(ui);
        let ground = ui.painter().add(egui::Shape::Noop);
        let pad_y = space::XL;
        let inner = egui::Rect::from_min_max(
            egui::pos2(col.min, full.min.y + pad_y),
            egui::pos2(col.max.max(col.min + 1.0), full.max.y),
        );
        let can = self.live.is_some();
        let h = size::SMALL_BUTTON_HEIGHT + 10.0;
        // how wide the buttons and the link are, to know whether they fit beside the wordmark
        let font = egui::FontId::proportional(size::CAPTION);
        let text_w = |s: &str| {
            ui.painter()
                .layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        };
        let bpad = HERO_PAD_X;
        let link_pad = ui.spacing().button_padding.x;
        let actions_w = HERO_BUTTONS
            .iter()
            .map(|(l, _)| text_w(l) + 2.0 * bpad)
            .sum::<f32>()
            + text_w("Quick start")
            + 2.0 * link_pad
            + HERO_BUTTONS.len() as f32 * space::MD
            + 1.0;
        let mark_w = (inner.width() * 0.24).clamp(150.0, 220.0);
        let ident = ui
            .scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XL;
                    crate::brand::wordmark(ui, mark_w, sf_core::APP_NAME);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = space::XS;
                        ui.label(
                            RichText::new(format!("Version {}", sf_core::DISPLAY_VERSION))
                                .size(theme::text::SMALL)
                                .color(t.text_muted),
                        );
                        self.hero_project(ui, can);
                    });
                })
                .response
                .rect
            })
            .inner;
        // the buttons at the right of the same row, or on a row of their own under it
        let one_row = ident.right() + space::XXXL + actions_w <= inner.right();
        let actions = if one_row {
            egui::Rect::from_min_max(
                egui::pos2(inner.right() - actions_w, ident.center().y - h / 2.0),
                egui::pos2(inner.right(), ident.center().y + h / 2.0),
            )
        } else {
            egui::Rect::from_min_max(
                egui::pos2(inner.left(), ident.bottom() + space::LG),
                inner.max,
            )
        };
        let used = ui
            .scope_builder(egui::UiBuilder::new().max_rect(actions), |ui| {
                // (one row: laid out from the right, so New Part ends where the column ends)
                let layout = if one_row {
                    egui::Layout::right_to_left(egui::Align::Center)
                } else {
                    egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true)
                };
                ui.with_layout(layout, |ui| {
                    ui.spacing_mut().item_spacing = vec2(space::MD, space::MD);
                    self.hero_actions(ui, h, can, one_row);
                })
                .response
                .rect
            })
            .inner;
        let bottom = ident.bottom().max(used.bottom());
        let band = egui::Rect::from_min_max(
            full.min,
            egui::pos2(full.max.x, (bottom + pad_y).min(full.max.y)),
        );
        ui.painter()
            .set(ground, egui::Shape::rect_filled(band, 0.0, t.surface));
        ui.painter().hline(
            band.x_range(),
            band.bottom() - theme::stroke::HAIRLINE / 2.0,
            egui::Stroke::new(theme::stroke::HAIRLINE, t.border),
        );
        band.height()
    }

    /// The project line of the hero band: "Project" and the folder's name as a link.
    fn hero_project(&mut self, ui: &mut egui::Ui, can: bool) {
        let t = theme::tokens_of(ui);
        let why = (!can).then_some(NO_SESSION);
        let project = self.home_project(ui.ctx());
        let name = crate::home::project_name(project.as_deref());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::SM;
            ui.label(
                RichText::new("Project")
                    .size(theme::text::SMALL)
                    .color(t.text_muted),
            );
            let link = ui.add(
                egui::Button::new(RichText::new(&name).size(theme::text::SMALL).underline())
                    .frame(false),
            );
            link.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, format!("Project {name}"))
            });
            let title = project
                .as_ref()
                .map_or_else(|| "Project".to_owned(), |p| p.display().to_string());
            if crate::tips::on(link, "home:Project", &title, why).clicked() && can {
                if let Some(p) = project {
                    self.last_folder = Some(p);
                }
                self.ask_file(crate::files::Purpose::Open);
            }
        });
    }

    /// Quick start and the four ways to begin, New Part last (the one primary, at the end of
    /// the row). `from_right`: the row is laid out from its right end, so they are added in the
    /// opposite order.
    fn hero_actions(&mut self, ui: &mut egui::Ui, h: f32, can: bool, from_right: bool) {
        if !from_right {
            self.hero_quick_start(ui, h);
        }
        let mut buttons = HERO_BUTTONS;
        if from_right {
            buttons.reverse();
        }
        self.hero_buttons(ui, h, can, buttons);
        if from_right {
            self.hero_quick_start(ui, h);
        }
    }

    /// The Quick start link of the hero band.
    fn hero_quick_start(&mut self, ui: &mut egui::Ui, h: f32) {
        let link = ui.add_sized(
            vec2(0.0, h),
            egui::Button::new(RichText::new("Quick start").size(size::CAPTION).underline())
                .frame(false),
        );
        link.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Quick start"));
        if crate::tips::on(link, "home:Quick start", "Quick start", None).clicked() {
            crate::home::toggle_quick_start(ui.ctx());
        }
    }

    /// The four ways to begin, in the order given.
    fn hero_buttons(&mut self, ui: &mut egui::Ui, h: f32, can: bool, buttons: [(&str, bool); 4]) {
        let t = theme::tokens_of(ui);
        let why = (!can).then_some(NO_SESSION);
        ui.spacing_mut().button_padding.x = HERO_PAD_X;
        for (label, primary) in buttons {
            let text = RichText::new(label).size(size::CAPTION);
            let b = if primary {
                egui::Button::new(text.color(t.text_on_accent)).fill(t.accent)
            } else {
                egui::Button::new(text)
            };
            let b = b.min_size(vec2(0.0, h)).corner_radius(radius::MD);
            let r = ui.add_enabled_ui(can, |ui| ui.add(b)).inner;
            if crate::tips::on(r, &format!("home:{label}"), label, why).clicked() {
                match label {
                    "Open..." => self.ask_file(crate::files::Purpose::Open),
                    "New Part" => self.new_document(DocKind::Part),
                    "New Assembly" => self.new_document(DocKind::Assembly),
                    _ => self.new_document(DocKind::Cam),
                }
            }
        }
    }

    /// The name of the document in front (or Home), small and muted.
    pub fn topbar_title(&self, ui: &mut egui::Ui) {
        let title = if self.home {
            "Home".to_owned()
        } else {
            self.docs[self.active].tagged()
        };
        ui.add(egui::Label::new(RichText::new(title).weak().size(size::CAPTION)).truncate());
    }
}

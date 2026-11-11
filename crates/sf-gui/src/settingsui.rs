//! The settings of the window in one place: how it looks, the keys, the SpaceMouse, and what the
//! program is (the About window with its credit line).

use eframe::egui::{self, Event, RichText, WidgetInfo, WidgetType};

use crate::ribbon::Edition;
use crate::settings::SECTIONS;
use crate::shell::Shell;
use crate::shortcuts::{ACTIONS, Combo};

/// The highest share of the screen the Settings window takes; what does not fit scrolls.
pub const MAX_SHARE: f32 = 0.85;

/// Where the window leaves its rectangle and the height of its scrolled part, for the tests
/// (`egui` temporary data, in points).
const WINDOW_RECT_ID: &str = "settings-window-rect";
const SCROLL_ROOM_ID: &str = "settings-scroll-room";
const SCROLL_RECT_ID: &str = "settings-scroll-rect";
/// A test may ask for this many made-up key rows more (to see that a longer list scrolls and the
/// window does not grow).
pub const EXTRA_KEY_ROWS_ID: &str = "settings-extra-key-rows";

/// The rectangle of the Settings window in the last frame it was drawn.
pub fn window_rect(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp(egui::Id::new(WINDOW_RECT_ID)))
}

/// The most the scrolled part of the Settings window was allowed to be, in the last frame.
pub fn scroll_room_of(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp(egui::Id::new(SCROLL_ROOM_ID)))
}

/// The part of the window the sections are seen in (the scrolled part), in the last frame.
pub fn scroll_rect(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp(egui::Id::new(SCROLL_RECT_ID)))
}

/// The width of the content: room for the longest row, never wider than the screen.
fn settings_width(screen: egui::Rect) -> f32 {
    420.0_f32.min(screen.width() - 40.0).max(200.0)
}

/// The height the scrolled sections may take, so that the whole window (title bar, sections,
/// footer) is at most `MAX_SHARE` of the screen.
fn scroll_room(ui: &egui::Ui, screen: egui::Rect) -> f32 {
    let s = ui.spacing();
    let row = s
        .interact_size
        .y
        .max(ui.text_style_height(&egui::TextStyle::Body));
    let title = ui
        .text_style_height(&egui::TextStyle::Heading)
        .max(s.interact_size.y)
        + 2.0 * s.item_spacing.y
        + 8.0;
    // the title bar, the separator and the footer, the frame's margins and some spare
    let reserved = title + 2.0 * row + 4.0 * s.item_spacing.y + s.window_margin.sum().y + 12.0;
    (screen.height() * MAX_SHARE - reserved).max(3.0 * row)
}

impl Shell {
    pub fn settings_open_window(&mut self) {
        self.settings_open = true;
    }

    /// The window of settings.
    pub fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        // a key being chosen: the next key pressed is the one
        if let Some(action) = self.capturing {
            let pressed = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        repeat: false,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, m)) = pressed {
                // the key chosen is not also pressed as an action
                ctx.input_mut(|i| i.consume_key(m, key));
                if key == egui::Key::Escape {
                    self.key_note = "The key was not changed".into();
                } else {
                    let combo = Combo {
                        command: m.command,
                        shift: m.shift,
                        alt: m.alt,
                        key,
                    };
                    match self.keys.set(action, combo) {
                        Ok(()) => {
                            self.key_note = format!("{} is now {}", label_of(action), combo.text())
                        }
                        Err(other) => {
                            self.key_note =
                                format!("{} is used by {}", combo.text(), label_of(other));
                        }
                    }
                }
                self.capturing = None;
            }
        }
        let screen = ctx.content_rect();
        let width = settings_width(screen);
        let shown = self
            .centred_tall(egui::Window::new("Settings"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(width);
                let room = scroll_room(ui, screen);
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new(SCROLL_ROOM_ID), room));
                // The scrolled part is given its whole room at once: a window's inner area is as
                // high as it was in the last frame, so a scroll area left to it grows a little
                // every frame (and the window creeps over the top of the screen meanwhile).
                let room_rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, room));
                let seen = ui.scope_builder(egui::UiBuilder::new().max_rect(room_rect), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("settings-scroll")
                        .max_height(room)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for name in SECTIONS {
                                self.settings_section(ui, name);
                            }
                        })
                        .inner_rect
                });
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new(SCROLL_RECT_ID), seen.inner));
                ui.separator();
                ui.label(
                    RichText::new("Changes are kept for the next time.")
                        .color(ui.visuals().weak_text_color()),
                );
            });
        if let Some(r) = shown {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(WINDOW_RECT_ID), r.response.rect));
        }
        if !open {
            self.settings_open = false;
            self.capturing = None;
        }
    }

    /// The About window.
    pub fn about_ui(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        egui::Window::new(format!("About {}", sf_core::APP_NAME))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                // a small screen at a large interface size: the window scrolls instead of going
                // past the edge (the update card under the diagnostics made it tall)
                let most = (ctx.content_rect().height() - 90.0).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("about-scroll")
                    .max_height(most)
                    .min_scrolled_height(most)
                    .show(ui, |ui| self.about_body(ui));
            });
        if !open {
            self.about_open = false;
        }
    }

    fn about_body(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            crate::brand::wordmark(ui, 300.0, &format!("{} wordmark", sf_core::APP_NAME));
            ui.add_space(6.0);
            crate::brand::picture(
                ui,
                "tux-of-valhalla",
                crate::brand::LOGO_PNG,
                120.0,
                "Tux of Valhalla logo",
            );
        });
        ui.add_space(6.0);
        ui.label(RichText::new(sf_core::APP_NAME).size(22.0).strong());
        ui.label(format!("Version {}", sf_core::DISPLAY_VERSION));
        ui.label("Parametric 3D design for parts, assemblies, drawings and cutting sheets, shared with an AI assistant that works beside you.");
        ui.add_space(6.0);
        ui.label(format!("Publisher: {}", sf_core::PUBLISHER));
        ui.label("Authors: Tux of Valhalla");
        ui.label(RichText::new(sf_core::credits::ORIGIN_CREDIT).weak());
        self.diagnostics_buttons(ui);
        ui.add_space(8.0);
        self.update_card(ui, "about");
    }
}

impl Shell {
    /// One section of the Settings window: a header that opens and closes it (remembered in the
    /// settings file) and its controls.
    fn settings_section(&mut self, ui: &mut egui::Ui, name: &'static str) {
        let open = self.settings_sections.is_open(name);
        let r = egui::CollapsingHeader::new(RichText::new(name).strong())
            .id_salt(format!("settings-section-{name}"))
            .open(Some(open))
            .show(ui, |ui| match name {
                "How it looks" => self.settings_look(ui),
                "Agent and menus" => self.settings_agent(ui),
                "Preview features" => self.settings_preview(ui),
                "3D mouse" => self.settings_mouse(ui),
                "Saving" => self.settings_saving(ui),
                _ => self.settings_keys(ui),
            });
        if r.header_response.clicked() {
            self.settings_sections.set_open(name, !open);
        }
    }

    fn settings_look(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut dark = self.dark;
            ui.radio_value(&mut dark, true, "Dark").widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    true,
                    self.dark,
                    "Dark theme setting",
                )
            });
            ui.radio_value(&mut dark, false, "Light").widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    true,
                    !self.dark,
                    "Light theme setting",
                )
            });
            if dark != self.dark {
                self.dark = dark;
                for d in &mut self.docs {
                    d.dirty = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Size of the interface");
            // While the handle is dragged the chosen value is only shown: the zoom is applied
            // when it is let go, because a zoom that changes under the pointer moves the window
            // and the handle and makes the whole interface shake.
            let pending_id = egui::Id::new("ui-scale-pending");
            let pending: Option<f32> = ui.ctx().data(|d| d.get_temp(pending_id));
            let mut pct = pending.unwrap_or_else(|| (self.ui_scale * 100.0).round());
            let r = ui.add(
                egui::Slider::new(&mut pct, 100.0..=200.0)
                    .step_by(10.0)
                    .suffix(" %"),
            );
            r.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Slider, true, "Size of the interface")
            });
            let chosen = if r.changed() { Some(pct) } else { pending };
            match chosen {
                Some(p) if !r.dragged() => {
                    ui.ctx().data_mut(|d| d.remove_temp::<f32>(pending_id));
                    self.set_scale(p / 100.0);
                }
                Some(p) => ui.ctx().data_mut(|d| {
                    d.insert_temp(pending_id, p);
                }),
                None => {}
            }
        });
        let mut edges = self.show_edges;
        let c = ui.checkbox(&mut edges, "Draw the edges of the model");
        c.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::Checkbox,
                true,
                edges,
                "Draw the edges of the model",
            )
        });
        if edges != self.show_edges {
            self.show_edges = edges;
            for d in &mut self.docs {
                d.dirty = true;
            }
        }
        ui.horizontal(|ui| {
            ui.label("Navigation cube");
            let was = self.cube_style;
            let combo = egui::ComboBox::from_id_salt("cube style")
                .selected_text(was.name())
                .show_ui(ui, |ui| {
                    for s in crate::viewcube::CubeStyle::ALL {
                        ui.selectable_value(&mut self.cube_style, s, s.name());
                    }
                });
            combo.response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::ComboBox, true, "Navigation cube style")
            });
            crate::tips::on(
                combo.response,
                "settings:Navigation cube",
                "Navigation cube",
                None,
            );
        });
    }

    fn settings_agent(&mut self, ui: &mut egui::Ui) {
        let mut agent = self.agent_open;
        let a = ui.checkbox(&mut agent, "Show the agent panel");
        a.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, agent, "Show the agent panel")
        });
        crate::tips::on(a, "settings:Agent panel", "Show the agent panel", None);
        self.agent_open = agent;
        let mut radial = self.radial_menu;
        let c = ui.checkbox(&mut radial, "Radial quick menu");
        c.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, radial, "Radial quick menu")
        });
        crate::tips::on(c, "settings:Radial menu", "Radial quick menu", None);
        self.radial_menu = radial;
        ui.horizontal_wrapped(|ui| {
            ui.label("Tools");
            let mut ed = self.edition;
            ui.radio_value(&mut ed, Edition::Basic, "Everyday tools")
                .widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::RadioButton,
                        true,
                        self.edition == Edition::Basic,
                        "Everyday tools only",
                    )
                });
            ui.radio_value(&mut ed, Edition::Full, "Everything")
                .widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::RadioButton,
                        true,
                        self.edition == Edition::Full,
                        "All the tools",
                    )
                });
            self.edition = ed;
        });
    }

    fn settings_preview(&mut self, ui: &mut egui::Ui) {
        let mut print = self.show_print;
        let c = ui.checkbox(&mut print, "Show Print (preview)");
        c.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, print, "Show Print (preview)")
        });
        crate::tips::on(c, "settings:Show Print", "Show Print (preview)", None);
        if print != self.show_print {
            self.show_print = print;
            if !print {
                self.print.open = false;
            }
        }
    }

    fn settings_mouse(&mut self, ui: &mut egui::Ui) {
        let sm = ui.button("SpaceMouse settings...");
        sm.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "SpaceMouse settings"));
        if sm.clicked() {
            self.sm.open = true;
        }
    }

    fn settings_keys(&mut self, ui: &mut egui::Ui) {
        let extra: usize = ui
            .ctx()
            .data(|d| d.get_temp(egui::Id::new(EXTRA_KEY_ROWS_ID)))
            .unwrap_or(0);
        // above the long list, so it is in reach without scrolling the section
        let all = ui.button("Reset all keys");
        all.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Reset all keys"));
        if crate::tips::on(all, "settings:Reset keys", "Reset all keys", None).clicked() {
            self.keys.reset_all();
            self.key_note = "All the keys are as they were".into();
        }
        if !self.key_note.is_empty() {
            ui.label(RichText::new(self.key_note.as_str()).weak());
        }
        egui::Grid::new("keys").num_columns(3).show(ui, |ui| {
            for (action, label) in ACTIONS {
                self.key_row(ui, action, label);
            }
            for k in 0..extra {
                ui.label(format!("Made-up action {}", k + 1));
                let _ = ui.button("none");
                ui.add_enabled(false, egui::Button::new("Reset"));
                ui.end_row();
            }
        });
    }

    /// One row of the keys: the action, its key (pressed to change it) and its own reset.
    fn key_row(&mut self, ui: &mut egui::Ui, action: &'static str, label: &'static str) {
        ui.label(label);
        let waiting = self.capturing == Some(action);
        let text = if waiting {
            "Press a key...".to_owned()
        } else {
            self.keys
                .get(action)
                .map_or_else(|| "none".to_owned(), Combo::text)
        };
        let b = ui.button(text);
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Key for {label}")));
        if crate::tips::on(b, "settings:Change key", "Change the key", None).clicked() {
            self.capturing = if waiting { None } else { Some(action) };
            self.key_note.clear();
        }
        let changed = !self.keys.is_default(action);
        let r = ui.add_enabled(changed, egui::Button::new("Reset"));
        r.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                changed,
                format!("Reset the key for {label}"),
            )
        });
        if r.clicked() {
            self.keys.reset(action);
        }
        ui.end_row();
    }
}

fn label_of(action: &str) -> &'static str {
    ACTIONS
        .iter()
        .find(|(a, _)| *a == action)
        .map_or("an action", |(_, l)| *l)
}

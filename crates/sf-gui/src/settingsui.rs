//! The settings of the window in one place: how it looks, the keys, the SpaceMouse, and what the
//! program is (the About window with its credit line).

use eframe::egui::{self, Event, Rect, RichText, WidgetInfo, WidgetType};

use crate::ribbon::Edition;
use crate::settings::SECTIONS;
use crate::shell::Shell;
use crate::shortcuts::{ACTIONS, Combo};
use crate::theme::{Layout, Look, Mode, space};

/// The least height of the room under the ribbon the About window is centred in; less, and it
/// is centred in the whole window (a small window at a large interface size).
const ABOUT_LEAST_ROOM: f32 = 240.0;

/// The least room between the ribbon and the status bar (points) that Settings is kept in; with
/// less (a small screen at a large interface size: 1000 px at 150 %) it may use the whole window,
/// so that more than its first sections are in sight as it opens (`tests/settings_window.rs`).
/// It scrolls in either.
pub const SETTINGS_LEAST_ROOM: f32 = 480.0;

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
fn scroll_room(ui: &egui::Ui, screen: egui::Rect, room: egui::Rect) -> f32 {
    let s = ui.spacing();
    let row = s
        .interact_size
        .y
        .max(ui.text_style_height(&egui::TextStyle::Body));
    // the title row of the dialog shell, the footer with its line, the frame's margins and some
    // spare
    let reserved = crate::dialogshell::title_height(ui, true)
        + crate::dialogshell::footer_height(ui)
        + s.window_margin.sum().y
        + 12.0;
    // (and the window fits the room it is kept in: between the ribbon and the status bar)
    ((screen.height() * MAX_SHARE).min(room.height()) - reserved).max(3.0 * row)
}

/// The accessibility name of a look's segment in Settings (`"Rose look setting"`).
pub fn look_setting_name(look: Look) -> &'static str {
    match look {
        Look::Frost => "Frost look setting",
        Look::Navy => "Navy look setting",
        Look::Rose => "Rose look setting",
    }
}

impl Shell {
    /// The room under the ribbon (and the top bar) and above the status bar, across the whole
    /// window (`screen`): where About and Settings are kept. The whole window when the ribbon
    /// has not been drawn yet or the room is lower than `least`.
    pub fn under_ribbon_room(&self, screen: Rect, least: f32) -> Rect {
        let top = self.ribbon_rect.bottom().max(screen.top());
        let bottom = if self.central.is_finite() && self.central.bottom() > top {
            self.central.bottom().min(screen.bottom())
        } else {
            screen.bottom()
        };
        let under = Rect::from_min_max(
            egui::pos2(screen.left(), top),
            egui::pos2(screen.right(), bottom),
        );
        if self.ribbon_rect.is_finite() && under.height() >= least {
            under
        } else {
            screen
        }
    }

    pub fn settings_open_window(&mut self) {
        self.settings_open = true;
    }

    /// A key being chosen (in Settings or in Customize): the next key pressed is the one.
    pub fn capture_key(&mut self, ctx: &egui::Context) {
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
    }

    /// The window of settings.
    pub fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        self.capture_key(ctx);
        let screen = ctx.content_rect();
        let width = settings_width(screen);
        let head = crate::dialogshell::Head::new("Settings")
            .purpose(crate::dialogshell::purpose_of("Settings"))
            .closable();
        // kept between the ribbon and the status bar (run 5: at 1280x720, kept in the whole
        // window, it lay over the bottom of the ribbon and over the status bar), in the middle
        // of the view across
        let mut keep = self.under_ribbon_room(screen, SETTINGS_LEAST_ROOM);
        // (and below the top of the view: the ribbon's bottom line lies a little above it, and a
        // Settings window tall enough to fill its room lay over that line; P2, with Messages)
        if keep != screen && self.central.is_finite() && self.central.top() < keep.bottom() {
            keep.min.y = keep.min.y.max(self.central.top());
        }
        let (area, _) = self.dialog_room();
        let at = egui::pos2(
            self.side_room().0.center().x,
            area.center().y.clamp(keep.top(), keep.bottom()),
        );
        let win = egui::Window::new("Settings")
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(at)
            .constrain_to(keep)
            .resizable(false);
        let shown = crate::dialogshell::show(ctx, egui::Id::new("Settings"), win, &head, |ui| {
            ui.set_width(width);
            let room = scroll_room(ui, screen, keep);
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
            // (no OK: a setting applies at once)
            crate::dialogshell::footer(ui, Some("Changes are kept for the next time."), |_| {});
        });
        if let Some(r) = shown.rect {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(WINDOW_RECT_ID), r));
        }
        if shown.closed {
            open = false;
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
        let title = format!("About {}", sf_core::APP_NAME);
        let head = crate::dialogshell::Head::new(&title).closable();
        // centred in the room under the ribbon (and the top bar), so a tall window does not lie
        // over the bar's words (floating layout at 125 %: over "Select: Anything"); the whole
        // window when the room under the ribbon is too small
        let screen = ctx.content_rect();
        // (and above the status bar: the bottom of the middle; run 5, at 1280x720 the window
        // lay over the status line)
        let room = self.under_ribbon_room(screen, ABOUT_LEAST_ROOM);
        let win = egui::Window::new(title.clone())
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, room.center() - screen.center());
        let shown = crate::dialogshell::show(ctx, egui::Id::new(&title), win, &head, |ui| {
            // a small screen at a large interface size: the window scrolls instead of going
            // past the edge (the update card under the diagnostics made it tall)
            let most = (room.height() - 90.0).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("about-scroll")
                .max_height(most)
                .min_scrolled_height(most)
                .show(ui, |ui| self.about_body(ui));
        });
        if shown.closed {
            open = false;
        }
        if !open {
            self.about_open = false;
        }
    }

    /// What the About window holds: who it is, centred (the wordmark, the logo, the name, the
    /// version and what the program does), and under a hairline the details, set from the left
    /// (publisher, authors, the origin credit, the diagnostics and the update card).
    fn about_body(&mut self, ui: &mut egui::Ui) {
        let t = crate::theme::tokens_of(ui);
        let text = crate::theme::text::BODY;
        ui.set_width(ABOUT_WIDTH);
        ui.vertical_centered(|ui| {
            ui.add_space(space::LG);
            crate::brand::wordmark(ui, 300.0, &format!("{} wordmark", sf_core::APP_NAME));
            ui.add_space(space::XL + space::MD);
            // the logo is drawn for a dark ground (its name in white): in a light look it sits
            // on a round badge in the dark text colour
            let badge = ui.painter().add(egui::Shape::Noop);
            let logo = crate::brand::picture_tinted(
                ui,
                "tux-of-valhalla",
                crate::brand::LOGO_PNG,
                96.0,
                "Tux of Valhalla logo",
                egui::Color32::WHITE,
            );
            if let Some(r) = logo.filter(|_| !ui.visuals().dark_mode) {
                ui.painter().set(
                    badge,
                    egui::Shape::circle_filled(r.center(), r.width() * 0.58, t.text),
                );
            }
            ui.add_space(space::LG + space::MD);
            ui.label(
                RichText::new(sf_core::APP_NAME)
                    .size(crate::theme::text::HEADING)
                    .strong()
                    .color(t.text_strong),
            );
            ui.label(
                RichText::new(format!("Version {}", sf_core::DISPLAY_VERSION))
                    .size(crate::theme::text::SMALL)
                    .color(t.text_muted),
            );
            ui.add_space(space::MD);
            ui.label(RichText::new("Parametric 3D design for parts, assemblies, drawings and cutting sheets, shared with an AI assistant that works beside you.").size(text));
        });
        ui.add_space(space::LG);
        ui.separator();
        ui.add_space(space::SM);
        ui.label(RichText::new(format!("Publisher: {}", sf_core::PUBLISHER)).size(text));
        ui.label(RichText::new("Authors: Tux of Valhalla").size(text));
        ui.add_space(space::XS);
        ui.label(
            RichText::new(sf_core::credits::ORIGIN_CREDIT)
                .size(crate::theme::text::SMALL)
                .color(t.text_muted),
        );
        self.diagnostics_buttons(ui);
        ui.add_space(space::LG);
        self.update_card(ui, "about");
    }
}

/// How wide the inside of the About window is, in points (the wordmark is 300).
const ABOUT_WIDTH: f32 = 340.0;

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
                "Messages" => self.settings_messages(ui),
                "Sketch" => {
                    self.settings_sketch(ui);
                    self.settings_over(ui);
                }
                "Preview features" => self.settings_preview(ui),
                "3D mouse" => self.settings_mouse(ui),
                "Saving" => self.settings_saving(ui),
                _ => self.settings_keys(ui),
            });
        if r.header_response.clicked() {
            self.settings_sections.set_open(name, !open);
        }
        // the same room under every section heading and its body
        ui.add_space(space::SM);
    }

    fn settings_look(&mut self, ui: &mut egui::Ui) {
        // the look (colour pack) and the mode, each a segmented control (a radio button per
        // choice to the accessibility tree)
        // one grid for the labelled rows: the labels line up and the controls start at one edge
        egui::Grid::new("settings-look-rows")
            .num_columns(2)
            .spacing([space::XL, space::SM])
            .show(ui, |ui| {
                ui.label("Look");
                let mut look = self.look;
                // every look of `Look::ALL`, so a new pack gets its segment without an edit here
                let options = Look::ALL.map(|l| (l, l.name(), look_setting_name(l)));
                let rs = crate::theme::paint::segmented(ui, &mut look, &options);
                for (r, (_, text, _)) in rs.into_iter().zip(options) {
                    crate::tips::on(r, "settings:Look", text, None);
                }
                self.set_look(look, self.dark);
                ui.end_row();

                ui.label("Mode");
                let mut dark = self.dark;
                let options = [
                    (true, "Dark", "Dark theme setting"),
                    (false, "Light", "Light theme setting"),
                ];
                let rs = crate::theme::paint::segmented(ui, &mut dark, &options);
                for (r, (_, text, _)) in rs.into_iter().zip(options) {
                    crate::tips::on(r, "settings:Mode", text, None);
                }
                self.set_look(self.look, dark);
                ui.end_row();

                ui.label("Layout");
                let mut layout = self.layout;
                let options = [
                    (Layout::Classic, "Classic", "Classic layout setting"),
                    (Layout::Floating, "Floating", "Floating layout setting"),
                ];
                let rs = crate::theme::paint::segmented(ui, &mut layout, &options);
                for (r, (_, text, _)) in rs.into_iter().zip(options) {
                    crate::tips::on(r, "settings:Layout", text, None);
                }
                self.set_layout(layout);
                ui.end_row();

                ui.label("Size of the interface");
                // While the handle is dragged the chosen value is only shown: the zoom is
                // applied when it is let go, because a zoom that changes under the pointer
                // moves the window and the handle and makes the whole interface shake.
                let pending_id = egui::Id::new("ui-scale-pending");
                let pending: Option<f32> = ui.ctx().data(|d| d.get_temp(pending_id));
                let mut pct = pending.unwrap_or_else(|| (self.ui_scale * 100.0).round());
                let r = crate::theme::paint::slider(
                    ui,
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
                ui.end_row();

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
                ui.end_row();
            });
        ui.add_space(space::SM);
        let mut edges = self.show_edges;
        let c = crate::theme::paint::checkbox(ui, &mut edges, "Draw the edges of the model");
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
        ui.add_space(space::SM);
        if crate::tips::button(ui, "Customize keys and ribbon...", None, "Customize", None)
            .clicked()
        {
            // (one window at a time: Customize takes the place of Settings)
            self.customize.open = true;
            self.settings_open = false;
        }
    }

    fn settings_agent(&mut self, ui: &mut egui::Ui) {
        let mut agent = self.agent_open;
        let a = crate::theme::paint::checkbox(ui, &mut agent, "Show the agent panel");
        a.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, agent, "Show the agent panel")
        });
        crate::tips::on(a, "settings:Agent panel", "Show the agent panel", None);
        self.agent_open = agent;
        let mut radial = self.radial_menu;
        let c = crate::theme::paint::checkbox(ui, &mut radial, "Radial quick menu");
        c.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, radial, "Radial quick menu")
        });
        crate::tips::on(c, "settings:Radial menu", "Radial quick menu", None);
        self.radial_menu = radial;
        if self.radial_menu {
            self.opening_setting(ui);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Tools");
            let mut ed = self.edition;
            let options = [
                (Edition::Basic, "Everyday tools", "Everyday tools only"),
                (Edition::Full, "Everything", "All the tools"),
            ];
            let rs = crate::theme::paint::segmented(ui, &mut ed, &options);
            for (r, (_, text, _)) in rs.into_iter().zip(options) {
                crate::tips::on(r, "settings:Tools", text, None);
            }
            self.edition = ed;
        });
        self.settings_connect(ui);
    }

    /// What to paste into an AI program (Claude Code, Claude Desktop, Antigravity, ...) so that it
    /// can work in this window: each piece has a button that copies it, nothing is left to type.
    fn settings_connect(&self, ui: &mut egui::Ui) {
        ui.add_space(crate::theme::space::SM);
        // folded: the texts are long and most people need them once
        let head = egui::CollapsingHeader::new(RichText::new("Connect an AI program").strong())
            .id_salt("connect-ai-program")
            .default_open(false)
            .show(ui, connect_body);
        head.header_response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::CollapsingHeader, true, "Connect an AI program")
        });
    }

    fn settings_preview(&mut self, ui: &mut egui::Ui) {
        let mut print = self.show_print;
        let c = crate::theme::paint::checkbox(ui, &mut print, "Show Print (preview)");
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
        let name = Some("SpaceMouse settings");
        if crate::tips::button(ui, "SpaceMouse settings...", name, "SpaceMouse", None).clicked() {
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
    pub(crate) fn key_row(&mut self, ui: &mut egui::Ui, action: &'static str, label: &'static str) {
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
        let why = (!changed).then_some("The key is as it was from the start.");
        if crate::tips::on(r, "settings:Reset key", "Reset", why).clicked() {
            self.keys.reset(action);
        }
        ui.end_row();
    }
}

impl Shell {
    /// Show a look in a mode; the 3D views are drawn again in it.
    pub fn set_look(&mut self, look: Look, dark: bool) {
        if look != self.look || dark != self.dark {
            self.look = look;
            self.dark = dark;
            for d in &mut self.docs {
                d.dirty = true;
            }
        }
    }

    /// Show the window in a layout (Classic or Floating). The 3D views are drawn again: a
    /// floating layout gives them the whole window.
    pub fn set_layout(&mut self, layout: Layout) {
        if layout != self.layout {
            self.layout = layout;
            for d in &mut self.docs {
                d.dirty = true;
            }
        }
    }

    /// Keep the session's look link (`settings.get`, `settings.set_look`) and the window in step:
    /// once a session is there it is given the link; a change a command asked for is taken (and
    /// remembered, as a click in Settings is); otherwise the link is told what the window shows.
    pub fn look_tick(&mut self, ctx: &egui::Context) {
        let Some(live) = &self.live else {
            return;
        };
        if !self.look_linked {
            self.look_linked = true;
            let link = self.look_link.clone();
            live.background(move |host| {
                let _ = host.run(move |s, _| sf_core::look::install(s, link));
            });
        }
        let (look, dark, layout) = (self.look, self.dark, self.layout);
        let mut asked = None;
        self.look_link.update(|s| {
            if s.asked {
                asked = Some((s.look, s.mode, s.layout));
                s.asked = false;
            } else {
                s.look = look;
                s.mode = Mode::of(dark);
                s.layout = layout;
            }
            s.window = true;
        });
        if let Some((l, m, lay)) = asked {
            self.set_look(l, m.is_dark());
            self.set_layout(lay);
            self.status = format!("Look: {}, {}", l.key(), m.key());
            ctx.request_repaint();
        }
        // the agent's pictures of the part (`view.render`) are drawn in this view's colours
        let palette = crate::theme::Tokens::of_dark(self.look, self.dark).view_palette();
        self.look_link.update(|s| s.view = Some(palette));
    }
}

pub(crate) fn label_of(action: &str) -> &'static str {
    ACTIONS
        .iter()
        .find(|(a, _)| *a == action)
        .map(|(_, l)| *l)
        .or_else(|| crate::ribboncustom::command(action).map(|c| c.label))
        .unwrap_or("an action")
}

/// The program the AI program starts: the AppImage when this runs from one, else this binary.
pub fn connect_command() -> String {
    std::env::var("APPIMAGE")
        .ok()
        .filter(|a| !a.is_empty())
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .map(|p| p.display().to_string())
        })
        .unwrap_or_else(|| sf_core::names::BINARY.into())
}

/// The `mcpServers` text most MCP programs read from a settings file.
pub fn mcp_json(exe: &str) -> String {
    let exe = exe.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "{{\"mcpServers\": {{\"{}\": {{\"command\": \"{exe}\", \"args\": [\"--mcp-stdio\"]}}}}}}",
        sf_core::names::BINARY
    )
}

/// The one line that adds this to Claude Code.
pub fn claude_code_command(exe: &str) -> String {
    format!(
        "claude mcp add {} -- '{}' --mcp-stdio",
        sf_core::names::BINARY,
        exe.replace('\'', "'\\''")
    )
}

/// How a copy button makes its text from the command that starts this program.
type TextOf = fn(&str) -> String;

/// The inside of the folded "Connect an AI program" part of Settings.
fn connect_body(ui: &mut egui::Ui) {
    ui.label(
        RichText::new(
            "Keep this window open, then give the AI program one of these. It works in the \
             document you have in front; every change still asks first (Agent panel).",
        )
        .weak(),
    );
    let make: [(&str, &str, TextOf); 3] = [
        (
            "Copy the MCP settings (JSON)",
            "settings:Copy MCP json",
            mcp_json,
        ),
        (
            "Copy the Claude Code command",
            "settings:Copy Claude Code command",
            claude_code_command,
        ),
        (
            "Copy only the command",
            "settings:Copy MCP command",
            |exe| format!("{exe} --mcp-stdio"),
        ),
    ];
    let shown = crate::agentlink::command_shown();
    for (label, key, text_of) in make {
        ui.horizontal_wrapped(|ui| {
            if crate::tips::button(ui, label, None, key, None).clicked() {
                // the fixed link is made now, on this press, and is what is copied
                let exe = crate::agentlink::command_made();
                ui.ctx().copy_text(text_of(&exe));
                // only the last copy is on the clipboard: only its button says "Copied"
                ui.data_mut(|d| d.insert_temp(egui::Id::new("connect-copied"), key));
            }
            if ui.data(|d| d.get_temp::<&'static str>(egui::Id::new("connect-copied"))) == Some(key)
            {
                ui.label(RichText::new("Copied").weak());
            }
        });
        ui.add(egui::Label::new(RichText::new(text_of(&shown)).small().monospace().weak()).wrap());
    }
    ui.label(
        RichText::new(
            "The path is a fixed link (~/.local/bin/norseparacad) to this program, made when you \
             copy: it keeps working when you update or move the program.",
        )
        .weak()
        .small(),
    );
}

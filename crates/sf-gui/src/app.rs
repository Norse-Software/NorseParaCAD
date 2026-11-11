//! The eframe application: ribbon on top, docked panels in the middle, status bar below.

use eframe::egui::{self, Color32, Key, Modifiers, RichText, Stroke};
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};

use crate::driver::Driver;
use crate::icons::size;
use crate::ribbon;
use crate::shell::{Shell, Tab};

/// Something the window does at a given second, for the check scripts.
pub struct Hook {
    pub at: f64,
    pub action: String,
    pub done: bool,
}

pub struct App {
    pub shell: Shell,
    pub dock: DockState<Tab>,
    pub driver: Option<Driver>,
    pub exit_after: Option<f64>,
    pub started: std::time::Instant,
    pub frames: u64,
    pub bench: bool,
    pub cpu_at_start: f64,
    pub reported: bool,
    /// The program closes whatever is unsaved (`--exit-after`): the window's close is not held.
    pub forced_close: bool,
    /// How many times a close of the window was held back to ask about unsaved documents.
    pub closes_held: u32,
    /// The close request of this frame was seen in `logic` already (`draw` does not see it twice).
    held_in_logic: bool,
    pub info: String,
    pub platform: String,
    pub hooks: Vec<Hook>,
    pub ui_ms_sum: f64,
    pub ui_ms_max: f64,
    pub window_after: f64,
    pub window_start: Option<(f64, f64, u64)>,
    /// Start looking for a SpaceMouse at the first frame (the real window; tests do not).
    pub spacemouse_on: bool,
    /// Print where the view is once the window has settled (for scripts that click on it).
    pub print_layout: bool,
    layout_printed: bool,
    saved_settings: crate::settings::Settings,
    /// The wish for the agent panel the dock was last made to match.
    agent_seen: bool,
    /// Whether the dock has the agent panel as of the last frame.
    agent_in_dock: bool,
}

/// How much of the width the Model panel has to begin with; the picture gets the rest.
const MODEL_FRACTION: f32 = 0.18;
/// The least width, in points, the Model panel and the picture keep when the window is narrow:
/// the tree's names (`XY Plane (hidden)`) are not cut off at the panel's edge.
const PANEL_MIN: f32 = 200.0;

struct Viewer<'a>(&'a mut Shell);

impl TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn title(&mut self, tab: &mut Tab) -> egui::WidgetText {
        match tab {
            Tab::Model => "Model".into(),
            Tab::Properties => "Properties".into(),
            Tab::Agent => "Agent".into(),
            Tab::View => "View".into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Tab) {
        match *tab {
            Tab::Model => self.0.model_ui(ui),
            Tab::Properties => self.0.properties_ui(ui),
            Tab::Agent => self.0.agent_ui(ui),
            Tab::View => {
                // (the start screen takes the whole middle instead of the dock: see `draw`)
                let tabs_h = size::TAB_STRIP + 12.0;
                let a = self.0.active;
                self.0.viewport_ui(ui, a, tabs_h);
                self.0.document_tabs_ui(ui);
            }
        }
    }

    /// The dock paints its tab headers as plain text; this gives each a name and a role in the
    /// accessibility tree, so a screen reader finds the panels and the keyboard can reach them.
    fn on_tab_button(&mut self, tab: &mut Tab, response: &egui::Response) {
        let name = match tab {
            Tab::Model => "Model",
            Tab::Properties => "Properties",
            Tab::Agent => "Agent",
            Tab::View => "View",
        };
        let selected = response.has_focus() || response.is_pointer_button_down_on();
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                format!("{name} tab"),
            )
        });
    }

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::new(*tab)
    }

    fn is_closeable(&self, tab: &Tab) -> bool {
        // the agent panel can be closed when no agent is used; View > Agent panel opens it again
        *tab == Tab::Agent
    }
}

pub fn cpu_seconds() -> f64 {
    // utime and stime of this process, in clock ticks of 1/100 s
    let Ok(s) = std::fs::read_to_string("/proc/self/stat") else {
        return 0.0;
    };
    let after = s.rsplit(") ").next().unwrap_or("");
    let f: Vec<&str> = after.split_whitespace().collect();
    let t = |i: usize| f.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
    (t(11) + t(12)) / 100.0
}

/// The colours of the window in the dark or the light theme: one place, so a test can read the
/// very colours the program shows (`tests/ui_crisp.rs` measures their contrast).
pub fn visuals(dark: bool) -> egui::Visuals {
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    if dark {
        v.panel_fill = Color32::from_rgb(31, 33, 38);
        v.extreme_bg_color = Color32::from_rgb(22, 24, 28);
        v.selection.bg_fill = Color32::from_rgb(46, 66, 92);
        v.widgets.hovered.bg_fill = Color32::from_rgb(58, 64, 74);
        v.widgets.active.bg_fill = Color32::from_rgb(76, 96, 124);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(110, 128, 152));
        v.widgets.active.bg_stroke = Stroke::new(1.0, Color32::from_rgb(130, 154, 186));
        // text: the grey of egui's own dark theme (140) gave 2:1 on a selected button; the
        // contrast test (tests/ui_crisp.rs) holds these to 4.5:1 on every ground they meet
        v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(214, 219, 226);
        v.widgets.inactive.fg_stroke.color = Color32::from_rgb(214, 219, 226);
        v.weak_text_color = Some(Color32::from_rgb(166, 174, 186));
        v.hyperlink_color = Color32::from_rgb(110, 175, 255);
        v.warn_fg_color = Color32::from_rgb(255, 189, 96);
        v.error_fg_color = Color32::from_rgb(255, 112, 100);
    } else {
        v.selection.bg_fill = Color32::from_rgb(196, 218, 246);
        v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(36, 40, 46);
        v.widgets.inactive.fg_stroke.color = Color32::from_rgb(36, 40, 46);
        v.weak_text_color = Some(Color32::from_rgb(88, 95, 106));
        v.hyperlink_color = Color32::from_rgb(0, 85, 170);
        v.warn_fg_color = Color32::from_rgb(140, 78, 0);
        v.error_fg_color = Color32::from_rgb(190, 30, 30);
    }
    v
}

impl App {
    pub fn new(shell: Shell) -> App {
        let saved_settings = shell.settings();
        let live = shell.live.is_some();
        let mut dock = DockState::new(vec![Tab::View]);
        let main = dock.main_surface_mut();
        let [_, _left] = main.split_left(NodeIndex::root(), MODEL_FRACTION, vec![Tab::Model]);
        // the model and the view, as in the old program's screen; the agent panel is there when an
        // agent can come in, and the properties when asked for
        let agent_in_dock = live && shell.agent_open;
        if agent_in_dock {
            let _ = main.split_right(NodeIndex::root(), 0.76, vec![Tab::Agent]);
        }
        let agent_seen = shell.agent_open;
        App {
            shell,
            dock,
            driver: None,
            exit_after: None,
            started: std::time::Instant::now(),
            frames: 0,
            bench: false,
            cpu_at_start: cpu_seconds(),
            reported: false,
            forced_close: false,
            closes_held: 0,
            held_in_logic: false,
            info: String::new(),
            platform: String::new(),
            hooks: Vec::new(),
            ui_ms_sum: 0.0,
            ui_ms_max: 0.0,
            window_after: 5.0,
            window_start: None,
            spacemouse_on: false,
            print_layout: false,
            layout_printed: false,
            saved_settings,
            agent_seen,
            agent_in_dock,
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let mut v = visuals(self.shell.dark);
        v.text_options.subpixel_binning =
            crate::fonts::wants_subpixel_binning(ctx.pixels_per_point());
        ctx.set_visuals(v);
        // text, straight lines and rectangles on whole physical pixels (egui's defaults; set here
        // so that nothing else can turn them off unseen, tests/ui_crisp.rs)
        ctx.tessellation_options_mut(|o| {
            o.round_text_to_pixels = true;
            o.round_line_segments_to_pixels = true;
            o.round_rects_to_pixels = true;
        });
        // the text sizes (icons::size): 13.5 for text, 12 for captions, 11 for group names; the old
        // program's screen had about 12 pixels, which was found too small
        ctx.all_styles_mut(|s| {
            use egui::{FontId, TextStyle};
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(size::TEXT));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(size::TEXT));
            s.text_styles
                .insert(TextStyle::Small, FontId::proportional(size::GROUP));
            s.text_styles
                .insert(TextStyle::Heading, FontId::proportional(size::TEXT + 4.0));
            s.text_styles
                .insert(TextStyle::Monospace, FontId::monospace(size::CAPTION));
            s.spacing.item_spacing = egui::vec2(6.0, 3.0);
            s.spacing.button_padding = egui::vec2(6.0, 2.0);
        });
    }

    /// The whole interface bigger or smaller: the sizes in points are all multiplied.
    fn apply_scale(&self, ctx: &egui::Context) {
        if (ctx.zoom_factor() - self.shell.ui_scale).abs() > 1e-3 {
            ctx.set_zoom_factor(self.shell.ui_scale);
        }
    }

    /// Open or close a panel the person asked for in the View tab.
    fn open_panels(&mut self) {
        let Some(tab) = self.shell.want_panel.take() else {
            return;
        };
        if let Some(found) = self.dock.find_tab(&tab) {
            self.dock.remove_tab(found);
        } else {
            let main = self.dock.main_surface_mut();
            let _ = main.split_right(NodeIndex::root(), 0.74, vec![tab]);
        }
        if tab == Tab::Agent {
            self.agent_in_dock = self.dock.find_tab(&tab).is_some();
            self.shell.agent_open = self.agent_in_dock;
            self.agent_seen = self.agent_in_dock;
        }
    }

    /// The Model panel is in the dock, or (`want` false) taken out of it while the Print sidebar
    /// is shown; it comes back where it was by default when the tab is left.
    fn sync_model_panel(&mut self, want: bool) {
        let has = self.dock.find_tab(&Tab::Model).is_some();
        if want && !has {
            let main = self.dock.main_surface_mut();
            let _ = main.split_left(NodeIndex::root(), MODEL_FRACTION, vec![Tab::Model]);
        } else if !want
            && has
            && let Some(found) = self.dock.find_tab(&Tab::Model)
        {
            self.dock.remove_tab(found);
        }
    }

    /// The agent panel follows `shell.agent_open` (changed in the settings), and the other way
    /// round when the cross on its tab closed it.
    fn sync_agent_panel(&mut self, after_dock: bool) {
        let has = self.dock.find_tab(&Tab::Agent).is_some();
        if after_dock {
            if has != self.agent_in_dock {
                self.agent_in_dock = has;
                self.shell.agent_open = has;
                self.agent_seen = has;
            }
        } else if self.shell.agent_open != self.agent_seen {
            self.agent_seen = self.shell.agent_open;
            if self.shell.agent_open != has {
                if has {
                    if let Some(found) = self.dock.find_tab(&Tab::Agent) {
                        self.dock.remove_tab(found);
                    }
                } else {
                    let main = self.dock.main_surface_mut();
                    let _ = main.split_right(NodeIndex::root(), 0.76, vec![Tab::Agent]);
                }
            }
            self.agent_in_dock = self.dock.find_tab(&Tab::Agent).is_some();
        }
    }

    /// Take what the session has told the bridge: a new scene, history, the rule log.
    fn pump_live(&mut self, ctx: &egui::Context) {
        let Some(live) = self.shell.live.as_mut() else {
            return;
        };
        live.set_context(ctx);
        let polled = live.poll();
        let answers = live.answers();
        let previews = live.previewed();
        if polled.foreign
            && let Some(e) = &mut self.shell.sketch
        {
            e.dirty = true;
        }
        if let Some(infos) = polled.docs {
            self.shell.reconcile_docs(&infos);
        }
        for p in previews {
            self.shell.previewed(p);
        }
        for scene in polled.scenes {
            self.shell.apply_scene(scene);
        }
        let any_answer = !answers.is_empty();
        for (name, result) in answers {
            self.shell.answered(&name, &result);
        }
        if any_answer {
            // what an answer changed (an exploded view, say) is drawn at once, not at the next event
            ctx.request_repaint();
        }
        self.run_hooks(ctx);
    }

    /// Things a check script asks the window to do at a time: approve what waits, or stop.
    fn run_hooks(&mut self, ctx: &egui::Context) {
        let secs = self.started.elapsed().as_secs_f64();
        let Some(live) = self.shell.live.as_ref() else {
            return;
        };
        let mut next: Option<f64> = None;
        for h in &mut self.hooks {
            if h.done {
                continue;
            }
            if secs >= h.at {
                h.done = true;
                match h.action.as_str() {
                    "approve" => {
                        if let Some(p) = live.gate.view().pending.first() {
                            live.gate.approve(p.id);
                        }
                    }
                    "refuse" => {
                        if let Some(p) = live.gate.view().pending.first() {
                            live.gate.deny(p.id);
                        }
                    }
                    "stop" => live.gate.stop(),
                    "undo" => live.undo_step(),
                    _ => {}
                }
            } else {
                next = Some(next.map_or(h.at - secs, |n: f64| n.min(h.at - secs)));
            }
        }
        if let Some(n) = next {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(n));
        }
    }

    /// Undo and Redo are taken at the start of the frame, before any panel or the sketch canvas
    /// has had the keys, so nothing drawn later can swallow them (unless somebody is typing: the
    /// text box then has its own undo).
    fn history_keys(&mut self, ctx: &egui::Context) {
        if self.shell.capturing.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        for (action, combo) in self.shell.keys.in_order() {
            if action != "Undo" && action != "Redo" {
                continue;
            }
            if !ctx.input_mut(|i| i.consume_key(combo.modifiers(), combo.key)) {
                continue;
            }
            if let Some(l) = &self.shell.live {
                if action == "Undo" {
                    l.undo_step();
                } else {
                    l.redo_step();
                }
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        // while a key is being chosen in the settings, the keys are not used
        let capturing = self.shell.capturing.is_some();
        let typing = ctx.egui_wants_keyboard_input();
        let mut quit = false;
        if !capturing {
            for (action, combo) in self.shell.keys.in_order() {
                // a key with no modifier is a letter when somebody is typing
                if typing && combo.weight() == 0 {
                    continue;
                }
                if !ctx.input_mut(|i| i.consume_key(combo.modifiers(), combo.key)) {
                    continue;
                }
                match action {
                    "Theme" => {
                        self.shell.dark = !self.shell.dark;
                        for d in &mut self.shell.docs {
                            d.dirty = true;
                        }
                    }
                    "Quit" => quit = true,
                    "Undo" => {
                        if let Some(l) = &self.shell.live {
                            l.undo_step();
                        }
                    }
                    "Redo" => {
                        if let Some(l) = &self.shell.live {
                            l.redo_step();
                        }
                    }
                    // a dialog for a file or a new document is up: the keys that would start
                    // another one wait until it is closed
                    _ if self.shell.modal_open() => {}
                    name => self.shell.run_command(name),
                }
            }
        }
        if !capturing {
            self.shell.print_tool_keys(ctx);
            if !typing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
                self.shell.run_command("Keyboard shortcuts");
            }
        }
        let esc = !capturing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        // a modal dialog first, then a support being placed, moved or selected
        if esc
            && (self.shell.quick_escape()
                || self.shell.close_topmost_dialog()
                || self.shell.print_support_escape()
                || self.shell.print_brush_escape()
                || self.shell.print_tool_escape())
        {
        } else if esc && self.shell.dialog.is_some() {
            self.shell.feature_dialog_close(false);
        } else if esc && self.shell.rule_form.is_some() {
            self.shell.rule_form = None;
            let a = self.shell.active;
            self.shell.docs[a].clear_preview();
        } else if esc && self.shell.markup.window_open() {
            self.shell.markup_escape();
        } else if esc && self.shell.note_edit.is_some() {
            self.shell.note_edit = None;
        } else if esc && self.shell.markup.symbols.form.is_some() {
            self.shell.markup.symbols.form = None;
        } else if esc && self.shell.sheet_tool.is_some() {
            if self.shell.sheet_clicks.is_empty() {
                self.shell.sheet_tool = None;
                self.shell.status = "The tool is off".into();
            } else {
                self.shell.sheet_clicks.clear();
            }
        } else if esc && self.shell.drag_mode {
            self.shell.drag_end();
            self.shell.drag_mode = false;
            self.shell.status = "Drag is off".into();
        } else if esc && self.shell.sketch.is_some() {
            self.shell.sketch_escape();
        } else if esc && self.shell.space.is_some() {
            self.shell.space_escape();
        } else if esc && self.shell.measuring {
            self.shell.run_command("Measure");
        } else if esc && self.shell.close_floating_window() {
        } else if esc {
            let a = self.shell.active;
            self.shell.docs[a].select(None);
        }
        // Delete removes the support selected in the Supports window or the 3D view
        if !capturing
            && !typing
            && self.shell.print_support_selected().is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete))
        {
            self.shell.print_support_delete();
        }
        if quit {
            self.shell.request_quit();
        }
    }

    /// The window's own close button (or the desktop asking the window to close): when a document
    /// has unsaved changes the close is held back and the questions of File > Exit are asked.
    /// Returns whether a close request was there to look at.
    fn hold_close(&mut self, ctx: &egui::Context) -> bool {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return false;
        }
        if self.shell.hold_window_close(self.forced_close) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closes_held += 1;
        }
        true
    }

    pub fn report(&mut self, ctx: &egui::Context) -> serde_json::Value {
        let secs = self.started.elapsed().as_secs_f64();
        let cpu = cpu_seconds() - self.cpu_at_start;
        let window = self.window_start.map(|(t0, c0, f0)| {
            let dt = (secs - t0).max(1e-9);
            serde_json::json!({"seconds": dt, "cpu_percent": 100.0 * (cpu_seconds() - c0) / dt, "frames": self.frames - f0})
        });
        let r = ctx.content_rect();
        let screen = [r.width(), r.height()];
        serde_json::json!({
            "window_after_start": window, "ui_ms_mean": self.ui_ms_sum / self.frames.max(1) as f64, "ui_ms_max": self.ui_ms_max,
            "comment": self.shell.docs[self.shell.active].comment,
            "frames": self.frames, "seconds": secs, "fps": self.frames as f64 / secs.max(1e-9),
            "cpu_seconds": cpu, "cpu_percent": 100.0 * cpu / secs.max(1e-9),
            "renders": self.shell.renders, "draw_ms_mean": self.shell.draw_ms_sum / self.shell.renders.max(1) as f64, "pick_ms_mean": self.shell.pick_ms_sum / self.shell.picks.max(1) as f64, "picks": self.shell.picks, "last_pick_ms": self.shell.last_pick_ms,
            "pixels_per_point": ctx.pixels_per_point(), "info": self.info, "platform": self.platform,
            "screen_points": screen,
            "native_pixels_per_point": ctx.input(|i| i.viewport().native_pixels_per_point),
            "log": self.shell.log,
            "camera": {
                "towards": self.shell.docs[self.shell.active].camera.towards,
                "up": self.shell.docs[self.shell.active].camera.up,
                "distance": self.shell.docs[self.shell.active].camera.distance,
                "target": self.shell.docs[self.shell.active].camera.target,
            },
            "view_rect": self.shell.viewport_rects.get(&self.shell.active).map(|r| [r.min.x, r.min.y, r.width(), r.height()]),
            "active": self.shell.active,
        })
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.shell.render.is_none() {
            self.shell.render = frame.wgpu_render_state().cloned();
            if let Some(r) = &self.shell.render {
                let info = r.adapter.get_info();
                self.info = format!("{} ({:?}, {})", info.name, info.device_type, info.driver);
            }
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let platform = frame.window_handle().ok().map(|h| match h.as_raw() {
                RawWindowHandle::Wayland(_) => "wayland",
                RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => "x11",
                _ => "other",
            });
            self.platform = platform.unwrap_or("unknown").to_owned();
            println!(
                "{}",
                serde_json::json!({"event": "created", "platform": self.platform, "adapter": self.info, "pixels_per_point": ctx.pixels_per_point()})
            );
            self.apply_theme(ctx);
        }
        // (`logic` runs also while the window is minimised and `ui` does not)
        self.held_in_logic = self.hold_close(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let t = std::time::Instant::now();
        self.draw(ui);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        self.ui_ms_sum += ms;
        self.ui_ms_max = self.ui_ms_max.max(ms);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(d) = self.driver.as_mut() {
            d.feed(ctx, raw_input, &mut self.shell);
        }
    }
}

impl App {
    /// What is on the screen now is the baseline: command-line choices are not remembered.
    pub fn forget_changes(&mut self) {
        self.saved_settings = self.shell.settings();
    }

    /// Write the settings when they have changed since the last time.
    fn remember_settings(&mut self) {
        let now = self.shell.settings();
        if now != self.saved_settings {
            if let Some(path) = &self.shell.settings_path {
                crate::settings::Settings::save(&now, path);
            }
            self.saved_settings = now;
        }
    }

    /// Everything the window shows. Takes no frame, so a test can run it without a GPU.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.frames += 1;
        let secs = self.started.elapsed().as_secs_f64();
        if self.window_start.is_none() && secs >= self.window_after {
            self.window_start = Some((secs, cpu_seconds(), self.frames));
        } else if self.window_start.is_none() && self.exit_after.is_some() {
            // one frame at the start of the quiet stretch, so its start is known (only a run that
            // is to report is woken for it: the stretch is only reported by `report`, and in a
            // test a wake that comes at 5 s keeps `Harness::run` from ever going idle)
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.window_after - secs));
        }
        if self.print_layout && !self.layout_printed && secs < 3.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(3.0 - secs));
        }
        if self.print_layout && !self.layout_printed && secs >= 3.0 {
            self.layout_printed = true;
            let r = self.shell.viewport_rects.get(&self.shell.active).copied();
            println!(
                "{}",
                serde_json::json!({"event": "layout", "view_rect": r.map(|r| [r.min.x, r.min.y, r.width(), r.height()]), "screen_points": [ctx.content_rect().width(), ctx.content_rect().height()], "ppp": ctx.pixels_per_point()})
            );
        }
        self.remember_settings();
        crate::fonts::install_once(&ctx);
        self.apply_theme(&ctx);
        self.apply_scale(&ctx);
        self.pump_live(&ctx);
        self.history_keys(&ctx);
        if self.spacemouse_on {
            self.spacemouse_on = false;
            self.shell.sm.start(&ctx);
        }
        self.shell.pump_spacemouse();
        if !std::mem::take(&mut self.held_in_logic) {
            self.hold_close(&ctx);
        }
        self.shell.gpu_memory_tick(&ctx);
        self.shell.autosave_tick(&ctx);
        self.shell.gpu_memory_ui(&ctx);
        self.shell.diagnostics_tick();
        self.shell.update_tick(&ctx);
        if self.shell.quit && self.shell.update_restart_now(&ctx) {
            self.shell.autosave_finish();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.shell.modal_tick();
        self.shell.spacemouse_window(&ctx);
        self.shell.document_windows(&ctx);
        self.shell.material_ui(&ctx);
        self.shell.section_ui(&ctx);
        self.shell.sketch_plane_ui(&ctx);
        self.shell.space_window(&ctx);
        self.shell.feature_dialog_ui(&ctx);
        self.shell.ops_ui(&ctx);
        self.shell.more_ui(&ctx);
        self.shell.family_ui(&ctx);
        self.shell.reps_ui(&ctx);
        self.shell.assembly_results_ui(&ctx);
        self.shell.note_ui(&ctx);
        self.shell.markup_ui(&ctx);
        self.shell.rules_ui(&ctx);
        self.shell.catalogue_ui(&ctx);
        self.shell.sheet_ui(&ctx);
        self.shell.styles_ui(&ctx);
        self.shell.paramwin_ui(&ctx);
        self.shell.render_ui(&ctx);
        self.shell.stress_ui(&ctx);
        self.shell.machine_ui(&ctx);
        self.shell.inspect_ui(&ctx);
        self.shell.print_tick(&ctx);
        self.shell.print_plates_ui(&ctx);
        self.shell.print_support_tick(&ctx);
        self.shell.anim_ui(&ctx);
        self.shell.sculpt_ui(&ctx);
        self.shell.settings_ui(&ctx);
        self.shell.quick_paint(&ctx);
        self.shell.about_ui(&ctx);
        self.shell.shortcut_sheet_ui(&ctx);
        self.shell.scripts_ui(&ctx);
        self.shell.filewins_ui(&ctx);
        self.shell.rule_form_ui(&ctx);
        self.shell.appearance_ui(&ctx);
        self.open_panels();
        self.shortcuts(&ctx);
        let dt = f64::from(ctx.input(|i| i.stable_dt).min(0.1));
        self.shell.explode_tick(dt);
        if self.shell.explo.playing || self.shell.explo.want {
            ctx.request_repaint();
        }
        if self.bench {
            let a = self.shell.active;
            self.shell.docs[a].camera.orbit(3.0, 0.0, 0.01);
            self.shell.docs[a].dirty = true;
            ctx.request_repaint();
        }
        if let Some(limit) = self.exit_after {
            let secs = self.started.elapsed().as_secs_f64();
            if secs >= limit {
                if !self.reported {
                    self.reported = true;
                    println!("{}", self.report(&ctx));
                }
                self.forced_close = true;
                self.shell.autosave_finish();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(limit - secs));
            }
        }

        if let Some(live) = &self.shell.live {
            let view = live.gate.view();
            if view.writing {
                egui::Panel::top("agent_banner").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let what = view
                            .pending
                            .first()
                            .map(|p| format!("waiting for you to allow {}", p.command))
                            .or_else(|| {
                                view.log
                                    .iter()
                                    .rev()
                                    .find(|e| e.outcome == sf_mcp::gate::Outcome::Running)
                                    .map(|e| format!("running {}", e.command))
                            })
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!("● Agent is writing: {what}"))
                                .color(Color32::from_rgb(255, 170, 40))
                                .strong(),
                        );
                        let stop = ui.add(
                            egui::Button::new(RichText::new("Stop").color(Color32::WHITE))
                                .fill(Color32::from_rgb(170, 40, 40)),
                        );
                        stop.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                "Stop agent now",
                            )
                        });
                        if stop.clicked() {
                            live.gate.stop();
                        }
                    });
                });
            }
        }
        let ribbon_panel = egui::Panel::top("ribbon").show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 2.0);
            // the quick-access bar: files, undo, the view, then the material and the colour
            ui.horizontal(|ui| {
                // the row is as tall as its tallest item (the selection box with its 13.5-point text);
                // say so before the first item is placed, or the wordmark sits at the top of the row
                ui.set_min_height(26.0);
                // the wordmark, far left, small; it is drawn only when the buttons, which have
                // their room first, leave enough: the width they took last frame is kept
                let need_id = egui::Id::new("quickbar-buttons-width");
                let need: Option<f32> = ui.ctx().data(|d| d.get_temp(need_id));
                let slot = crate::brand::WORDMARK_BAR_WIDTH + 8.0;
                let wordmark = need.is_none_or(|n| ui.available_width() >= n + slot + 12.0);
                let row_left = ui.min_rect().left();
                if wordmark {
                    crate::brand::wordmark_small(ui);
                    ui.add_space(5.0);
                }
                for (icon, name, enabled) in [
                    ("new", "New", true),
                    ("open", "Open", true),
                    ("save", "Save", true),
                ] {
                    if ribbon::icon_button(ui, &mut self.shell.icons, icon, name, enabled).clicked()
                    {
                        self.shell.run_command(name);
                    }
                }
                ui.separator();
                let (can_undo, can_redo) = match &self.shell.live {
                    Some(l) => (!l.undo.is_empty(), !l.redo.is_empty()),
                    None => (false, false),
                };
                if ribbon::icon_button(ui, &mut self.shell.icons, "undo", "Undo", can_undo)
                    .clicked()
                {
                    self.shell.run_command("Undo");
                }
                if ribbon::icon_button(ui, &mut self.shell.icons, "redo", "Redo", can_redo)
                    .clicked()
                {
                    self.shell.run_command("Redo");
                }
                ui.separator();
                for (icon, name) in [
                    ("fit", "Fit"),
                    ("iso", "Iso"),
                    ("ortho", "Orthographic"),
                    ("grid", "Grid"),
                    ("measure", "Measure"),
                ] {
                    let why = self.shell.why_grey(name);
                    if ribbon::icon_button_why(
                        ui,
                        &mut self.shell.icons,
                        icon,
                        name,
                        why.is_none(),
                        why.as_deref(),
                    )
                    .clicked()
                    {
                        self.shell.run_command(name);
                    }
                }
                // what a click in the 3D view may pick
                let filter = &mut self.shell.select_filter;
                let r = egui::ComboBox::from_id_salt("select filter")
                    .selected_text(format!("Select: {}", filter.label()))
                    .show_ui(ui, |ui| {
                        for f in crate::selection::Filter::ALL {
                            if ui.selectable_label(*filter == f, f.label()).clicked() {
                                *filter = f;
                            }
                        }
                    });
                r.response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Selection filter")
                });
                crate::tips::on(
                    r.response,
                    "view:Selection filter",
                    "Selection filter",
                    None,
                );
                ui.separator();
                // (in a narrow window the field gives way: it shortens its words with "..." and,
                // when even a short stub does not fit before what must follow it (`after`, the
                // icons and the field behind it), it is left out; the icon beside it stays and
                // opens the same window, and its tip names it)
                let field = |ui: &mut egui::Ui,
                             text: &str,
                             width: f32,
                             after: f32,
                             key: &str,
                             why: Option<&str>| {
                    let room = ui.available_width() - after;
                    if room < 56.0 {
                        return false;
                    }
                    let r = ui.add(
                        egui::Button::new(RichText::new(text).size(size::CAPTION))
                            .truncate()
                            .min_size(egui::vec2(width.min(room), 24.0)),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text)
                    });
                    crate::tips::on(r, key, key, why).clicked()
                };
                let words = self.shell.material_words();
                let why = self.shell.why_grey("Material");
                let on = why.is_none();
                if ui
                    .add_enabled_ui(on, |ui| {
                        field(ui, &words, 150.0, 72.0, "Material", why.as_deref())
                    })
                    .inner
                {
                    self.shell.run_command("Material");
                }
                if ribbon::icon_button_why(
                    ui,
                    &mut self.shell.icons,
                    "material",
                    "Material",
                    on,
                    why.as_deref(),
                )
                .clicked()
                {
                    self.shell.run_command("Material");
                }
                let words = self.shell.appearance_words();
                let why = self.shell.why_grey("Appearance");
                let on = why.is_none();
                if ui
                    .add_enabled_ui(on, |ui| {
                        field(ui, &words, 130.0, 36.0, "Appearance", why.as_deref())
                    })
                    .inner
                {
                    self.shell.run_command("Appearance");
                }
                if ribbon::icon_button_why(
                    ui,
                    &mut self.shell.icons,
                    "appearance",
                    "Appearance",
                    on,
                    why.as_deref(),
                )
                .clicked()
                {
                    self.shell.run_command("Appearance");
                }
                let used = ui.min_rect().right() - row_left - if wordmark { slot } else { 0.0 };
                ui.ctx().data_mut(|d| d.insert_temp(need_id, used));
                if ui.available_width() > 150.0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let title = if self.shell.home {
                            "Home".to_owned()
                        } else {
                            self.shell.docs[self.shell.active].tagged()
                        };
                        ui.label(RichText::new(title).weak().size(size::CAPTION));
                    });
                }
            });
            // the tabs
            let assembly = self.shell.docs[self.shell.active].kind == crate::docs::Kind::Assembly;
            self.shell.sync_document_tab();
            self.shell.sync_sketch_tab();
            self.shell.sync_print_tab();
            let sketching = self.shell.ribbon_before_sketch.is_some();
            let mut tabs = ribbon::tabs_now(assembly, sketching);
            // the Print tab (F16, preview) only when the setting says so, after the others so
            // their numbers stay as they are
            if self.shell.show_print && !assembly {
                tabs.push(crate::printui::TAB);
            }
            self.shell.ribbon_tab = self.shell.ribbon_tab.min(tabs.len() - 1);
            // the Everyday tools edition has no Sculpt tab: go to 3D Model instead
            if self.shell.edition == ribbon::Edition::Basic
                && ribbon::tab_is_advanced(tabs[self.shell.ribbon_tab])
            {
                self.shell.ribbon_tab = 1;
            }
            ribbon::note_content(ui.ctx(), (self.shell.ribbon_tab, sketching));
            let mut more_pressed = None;
            // the room the ribbon's groups have: the window from the left of this panel to its
            // right edge, less the pinned group (it is reserved first, so nothing is under it)
            let ribbon_left = ui.max_rect().left();
            let ribbon_right = ui.ctx().content_rect().right() - 8.0;
            let pin_now = ribbon::pinned_width(ui, tabs[self.shell.ribbon_tab], self.shell.edition);
            let ribbon_room = (ribbon_right - ribbon_left - pin_now - 4.0).max(60.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for i in ribbon::tab_order(&tabs) {
                    let key = &tabs[i];
                    if self.shell.edition == ribbon::Edition::Basic && ribbon::tab_is_advanced(key)
                    {
                        continue;
                    }
                    let name = key;
                    let selected = self.shell.ribbon_tab == i;
                    let font = egui::FontId::proportional(size::CAPTION);
                    let w = ui
                        .painter()
                        .layout_no_wrap((*name).to_owned(), font.clone(), Color32::WHITE)
                        .size()
                        .x
                        + 22.0;
                    let (rect, r) = ui.allocate_exact_size(
                        egui::vec2(w, size::TAB_STRIP - 2.0),
                        egui::Sense::click(),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            selected,
                            *name,
                        )
                    });
                    let v = ui.visuals();
                    if selected {
                        ui.painter().rect(
                            rect,
                            2.0,
                            v.selection.bg_fill,
                            egui::Stroke::NONE,
                            egui::StrokeKind::Inside,
                        );
                    } else if r.hovered() {
                        ui.painter().rect(
                            rect,
                            2.0,
                            v.widgets.hovered.bg_fill,
                            egui::Stroke::NONE,
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        *name,
                        font,
                        v.text_color(),
                    );
                    let r = crate::tips::on(r, &format!("tab:{name}"), name, None);
                    if r.clicked() {
                        self.shell.ribbon_tab = i;
                    }
                }
                // a tab wider than the window (the interface at 200 %): all its buttons are in a
                // menu here too, inside the window
                let tab_name = tabs[self.shell.ribbon_tab];
                let edition = self.shell.edition;
                let window = ui.ctx().content_rect();
                let overflow = ribbon::tab_overflows(ui, tab_name, edition, ribbon_room);
                // the prompt for the next click of a sketch, at the right end of the tab strip
                // (painted, so it is not a second control of the same name as the line under the
                // canvas)
                if tab_name == "Sketch"
                    && !overflow
                    && let Some(e) = &self.shell.sketch
                {
                    let font = egui::FontId::proportional(size::CAPTION);
                    let row = ui.min_rect();
                    let text = e.prompt();
                    let galley = ui.painter().layout_no_wrap(
                        text.to_owned(),
                        font,
                        ui.visuals().weak_text_color(),
                    );
                    if galley.size().x < window.right() - 12.0 - row.right() - 12.0 {
                        let at = egui::pos2(
                            window.right() - 12.0 - galley.size().x,
                            row.center().y - galley.size().y / 2.0,
                        );
                        ui.painter().galley(at, galley, Color32::PLACEHOLDER);
                    }
                }
                if overflow {
                    let looks = self.shell.ribbon_looks(tab_name);
                    let lit = self.shell.tools_in_use(tab_name);
                    let look = |label: &str| {
                        let mut l = looks.get(label).cloned().unwrap_or_default();
                        l.selected |= lit.contains(&label);
                        l
                    };
                    // at the right edge of the window, whatever the width of the panel is
                    let row = ui.min_rect();
                    let place = egui::Rect::from_min_max(
                        egui::pos2(window.right() - 130.0, row.top()),
                        egui::pos2(window.right() - 6.0, row.bottom()),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(place)
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        |ui| {
                            more_pressed = ribbon::more_menu(
                                ui,
                                &mut self.shell.icons,
                                tab_name,
                                edition,
                                &look,
                                window.height(),
                                ribbon_room,
                            );
                        },
                    );
                }
            });
            if let Some(pressed) = more_pressed {
                self.shell
                    .ribbon_press(tabs[self.shell.ribbon_tab], pressed);
            }
            ui.separator();
            // the ribbon itself: it scrolls sideways when the window is too narrow for it
            let tab = tabs[self.shell.ribbon_tab];
            let edition = self.shell.edition;
            let looks = self.shell.ribbon_looks(tab);
            let lit = self.shell.tools_in_use(tab);
            let look = |label: &str| {
                let mut l = looks.get(label).cloned().unwrap_or_default();
                l.selected |= lit.contains(&label);
                l
            };
            let mut pressed = None;
            let top = ui.cursor().top();
            let height = 120.0;
            // the groups that fit, whole, from the left; the pinned group at the right edge
            let region = egui::Rect::from_min_size(
                egui::pos2(ribbon_left, top),
                egui::vec2(ribbon_room, height),
            );
            let p = ui
                .scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(region)
                        .layout(egui::Layout::left_to_right(egui::Align::TOP)),
                    |ui| {
                        ribbon::show_groups(
                            ui,
                            &mut self.shell.icons,
                            tab,
                            edition,
                            &look,
                            ribbon_room,
                        )
                    },
                )
                .inner;
            pressed = pressed.or(p);
            let pin = ribbon::pinned_width(ui, tab, edition);
            if pin > 0.0 {
                let place = egui::Rect::from_min_size(
                    egui::pos2(ribbon_right - pin, top),
                    egui::vec2(pin, height),
                );
                let p = ui
                    .scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(place)
                            .layout(egui::Layout::left_to_right(egui::Align::TOP)),
                        |ui| ribbon::show_pinned(ui, &mut self.shell.icons, tab, edition, &look),
                    )
                    .inner;
                pressed = pressed.or(p);
            }
            if let Some(pressed) = pressed {
                self.shell.ribbon_press(tab, pressed);
            }
        });
        self.shell.ribbon_rect = ribbon_panel.response.rect;

        egui::Panel::bottom("status").show(ui, |ui| {
            // the right side (units, interface size, the body under the pointer) keeps its room;
            // a long message on the left is shortened with "..." instead of running under it
            let status = self.shell.status.clone();
            egui::Sides::new().shrink_left().truncate().show(
                ui,
                |ui| {
                    ui.label(RichText::new(status).size(size::CAPTION));
                },
                |ui| {
                    // the size of the interface
                    let shell = &mut self.shell;
                    if ribbon::icon_button(
                        ui,
                        &mut shell.icons,
                        "zoom",
                        "Bigger interface",
                        shell.ui_scale < 2.0,
                    )
                    .clicked()
                    {
                        shell.run_command("Bigger");
                    }
                    ui.label(
                        RichText::new(format!("{:.0}%", shell.ui_scale * 100.0))
                            .size(size::CAPTION),
                    );
                    if ribbon::icon_button(
                        ui,
                        &mut shell.icons,
                        "search",
                        "Smaller interface",
                        shell.ui_scale > 1.0,
                    )
                    .clicked()
                    {
                        shell.run_command("Smaller");
                    }
                    ui.label(RichText::new("mm").weak().size(size::CAPTION));
                    let d = &shell.docs[shell.active];
                    let sel = match d.hovered.or(d.selected) {
                        Some((b, _)) => d.body(b).map_or(String::new(), |b| b.name.clone()),
                        None => String::new(),
                    };
                    ui.label(
                        RichText::new(format!("{}   {}", sel, self.info))
                            .weak()
                            .size(size::GROUP),
                    );
                },
            );
        });

        egui::CentralPanel::default().show(ui, |ui| {
            self.shell.central = ui.max_rect();
            self.shell.screen = ui.ctx().content_rect();
            if self.shell.home {
                self.shell.home_ui(ui);
                return;
            }
            let mut style = Style::from_egui(ui.style().as_ref());
            style.separator.extra = PANEL_MIN;
            self.sync_agent_panel(false);
            // the Print tab: the sidebar at the left, in place of the Model panel (the Objects
            // tree is its list of bodies)
            let side = self.shell.print_sidebar_wanted();
            self.sync_model_panel(!side);
            if side {
                let avail = ui.available_width();
                let most = (avail * 0.6).clamp(120.0, 560.0);
                let least = 200.0_f32.min(most);
                egui::Panel::left("print_sidebar")
                    .resizable(true)
                    .default_size(crate::printsidebar::WIDTH.min(most))
                    .size_range(least..=most)
                    .show(ui, |ui| self.shell.print_sidebar_ui(ui));
            }
            DockArea::new(&mut self.dock)
                .style(style)
                .show_close_buttons(true)
                .show_inside(ui, &mut Viewer(&mut self.shell));
            self.sync_agent_panel(true);
        });
    }
}

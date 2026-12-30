//! The eframe application: ribbon on top, docked panels in the middle, status bar below.

use eframe::egui::{self, Color32, Key, Modifiers, RichText};
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};

use crate::driver::Driver;
use crate::floating;
use crate::icons::size;
use crate::ribbon;
use crate::shell::{Shell, Tab};
use crate::theme::Layout;

/// Something the window does at a given second, for the check scripts.
pub struct Hook {
    pub at: f64,
    pub action: String,
    pub done: bool,
}

pub struct App {
    pub shell: Shell,
    /// The docks of the classic layout.
    pub dock: DockState<Tab>,
    /// The docks of the floating layout: the 3D view on the main surface and the cards as window
    /// surfaces (`floating.rs`); made when the layout is first shown.
    pub float_dock: Option<DockState<Tab>>,
    /// The layout of the last frame (a change is caught up with at the next).
    layout_seen: Layout,
    /// The view the floating cards were last placed for (cards not moved by hand follow it).
    cards_placed_for: Option<egui::Rect>,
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
    /// For the log (BUG-33, the File tab that did not open): a menu or list was open in the
    /// frame before; the ribbon tab as it was seen, and whether a click chose it.
    popup_was_open: bool,
    tab_seen: usize,
    /// Print where the view is once the window has settled (for scripts that click on it).
    pub print_layout: bool,
    layout_printed: bool,
    saved_settings: crate::settings::Settings,
    /// The wish for the agent panel the dock was last made to match.
    agent_seen: bool,
    /// Whether the dock has the agent panel as of the last frame.
    agent_in_dock: bool,
    /// The Model panel's share of the split it had with the 3D view when the Print sidebar took
    /// its place (dragged or not), given back when the panel returns.
    model_fraction: f32,
    /// The classic panels as last seen: noted in the settings when the person changes them.
    panels_seen: Option<serde_json::Value>,
    /// The classic panels pulled out as windows, as last seen.
    windows_seen: Option<Vec<egui_dock::SurfaceIndex>>,
}

/// How much of the width the Model panel has to begin with; the picture gets the rest.
const MODEL_FRACTION: f32 = 0.18;
/// The least width, in points, the Model panel and the picture keep when the window is narrow:
/// the tree's names (`XY Plane (hidden)`) are not cut off at the panel's edge.
const PANEL_MIN: f32 = 200.0;

/// Where the floating layout's top bar puts the tabs, the tools and the search.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TopBar {
    OneRow,
    ToolsUnder,
    SearchUnder,
    ThreeRows,
}

/// The dock's tab viewer: the shell, the tabs that are in front in their dock (they get the
/// underline), and whether the layout is the floating one.
struct Viewer<'a>(&'a mut Shell, Vec<Tab>, bool);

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
            // the Print tab: print controls in place of the CAD properties (printright.rs)
            Tab::Properties if self.0.print_sidebar_wanted() => self.0.print_right_ui(ui),
            Tab::Properties => self.0.properties_ui(ui),
            Tab::Agent => self.0.agent_ui(ui),
            Tab::View if self.2 => {
                // the floating layout: the view to the edges, the document tabs a card over it
                let a = self.0.active;
                self.0.viewport_ui(ui, a, 0.0);
                let view = self
                    .0
                    .viewport_rects
                    .get(&a)
                    .copied()
                    .unwrap_or(ui.max_rect());
                floating_document_tabs(ui.ctx(), self.0, view);
            }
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
        // the tab in front of its dock: the accent underline (the dock itself paints the strip
        // flat, `dock_style`)
        if self.1.contains(tab) || response.clicked() {
            let t = crate::theme::tokens(&response.ctx);
            let painter = response.ctx.layer_painter(response.layer_id);
            crate::theme::paint::underline(&painter, response.rect, &t);
        }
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

    /// The 3D view never leaves the floating layout's main surface.
    fn allowed_in_windows(&self, tab: &mut Tab) -> bool {
        !(self.2 && *tab == Tab::View)
    }

    /// The floating layout's view is not in a scrolled area: it is as big as its leaf.
    fn scroll_bars(&self, tab: &Tab) -> [bool; 2] {
        if self.2 && *tab == Tab::View {
            [false, false]
        } else {
            [true, true]
        }
    }

    /// The floating layout's view has no margin round it: it reaches the edges.
    fn tab_style_override(
        &self,
        tab: &Tab,
        global: &egui_dock::TabStyle,
    ) -> Option<egui_dock::TabStyle> {
        (self.2 && *tab == Tab::View).then(|| {
            let mut s = global.clone();
            s.tab_body.inner_margin = egui::Margin::ZERO;
            s
        })
    }
}

/// The floating layout's document tabs: a card at the bottom middle of the view.
fn floating_document_tabs(ctx: &egui::Context, shell: &mut Shell, view: egui::Rect) {
    let t = crate::theme::tokens(ctx);
    let w = (view.width() * 0.6).clamp(160.0, (view.width() - 2.0 * floating::INSET).max(160.0));
    egui::Area::new(egui::Id::new("floating-document-tabs"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(egui::pos2(view.center().x, view.bottom() - floating::INSET))
        .constrain_to(view)
        .show(ctx, |ui| {
            floating::card_frame(&t, ui.visuals(), crate::theme::radius::LG)
                .inner_margin(egui::Margin::same(floating::MARGIN as i8))
                .show(ui, |ui| {
                    ui.set_width(w);
                    shell.document_tabs_strip(ui);
                });
        });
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

/// The colours of the window in the default look (Frost), dark or light: one place, so a test can
/// read the very colours the program shows (`tests/ui_crisp.rs` measures their contrast). Made
/// from the tokens (`theme`); `visuals_for` gives those of another look.
pub fn visuals(dark: bool) -> egui::Visuals {
    visuals_for(crate::theme::Look::Frost, dark)
}

/// The colours of the window in a look, dark or light.
pub fn visuals_for(look: crate::theme::Look, dark: bool) -> egui::Visuals {
    crate::theme::visuals(&crate::theme::Tokens::of_dark(look, dark))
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
        // as the person left the panels; the Agent panel as the setting says
        if let Some(mut saved) = crate::paneldock::from_json(&shell.panels) {
            if saved.find_tab(&Tab::Model).is_none() {
                let main = saved.main_surface_mut();
                let _ = main.split_left(NodeIndex::root(), MODEL_FRACTION, vec![Tab::Model]);
            }
            match saved.find_tab(&Tab::Agent) {
                Some(found) if !agent_in_dock => {
                    saved.remove_tab(found);
                }
                None if agent_in_dock => {
                    let main = saved.main_surface_mut();
                    let _ = main.split_right(NodeIndex::root(), 0.76, vec![Tab::Agent]);
                }
                _ => {}
            }
            dock = saved;
        }
        let agent_seen = shell.agent_open;
        let layout_seen = shell.layout;
        App {
            shell,
            dock,
            float_dock: None,
            layout_seen,
            cards_placed_for: None,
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
            popup_was_open: false,
            tab_seen: usize::MAX,
            print_layout: false,
            layout_printed: false,
            saved_settings,
            agent_seen,
            agent_in_dock,
            model_fraction: MODEL_FRACTION,
            panels_seen: None,
            windows_seen: None,
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        // the look's tokens, and egui's visuals and style made from them (`theme::apply`): the
        // text sizes are `theme::text` (13.5 for text and buttons; the old program's screen had
        // about 12 pixels, which was found too small)
        let t = crate::theme::Tokens::of_dark(self.shell.look, self.shell.dark);
        crate::theme::install(
            ctx,
            &t,
            crate::fonts::wants_subpixel_binning(ctx.pixels_per_point()),
        );
        // text, straight lines and rectangles on whole physical pixels (egui's defaults; set here
        // so that nothing else can turn them off unseen, tests/ui_crisp.rs)
        ctx.tessellation_options_mut(|o| {
            o.round_text_to_pixels = true;
            o.round_line_segments_to_pixels = true;
            o.round_rects_to_pixels = true;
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
        if self.floating() {
            if self.has_panel(tab) {
                self.remove_card(tab);
            } else {
                self.add_card(tab);
            }
        } else if let Some(found) = self.dock.find_tab(&tab) {
            self.dock.remove_tab(found);
        } else {
            let main = self.dock.main_surface_mut();
            let _ = main.split_right(NodeIndex::root(), 0.74, vec![tab]);
        }
        if tab == Tab::Agent {
            self.agent_in_dock = self.has_panel(tab);
            self.shell.agent_open = self.agent_in_dock;
            self.agent_seen = self.agent_in_dock;
        }
    }

    /// The Print tab's right-hand panel (print controls, printright.rs) is opened once when the
    /// tab comes to the front, if the Properties panel it takes the place of was closed; when the
    /// tab is left it is closed again if the tab opened it (and the person did not close it).
    fn sync_print_right(&mut self, side: bool) {
        if !side {
            self.shell.print.right_asked = false;
            if std::mem::take(&mut self.shell.print.right_opened) && self.has_panel(Tab::Properties)
            {
                // (at once, before the Model panel comes back: it takes its width from the
                // dock as it is then)
                self.shell.want_panel = Some(Tab::Properties);
                self.open_panels();
            }
        } else if !self.shell.print.right_asked {
            self.shell.print.right_asked = true;
            if !self.has_panel(Tab::Properties) {
                self.shell.want_panel = Some(Tab::Properties);
                self.shell.print.right_opened = true;
            }
        }
    }

    /// The Model panel is in the dock, or (`want` false) taken out of it while the Print sidebar
    /// is shown; it comes back where it was by default when the tab is left.
    fn sync_model_panel(&mut self, want: bool) {
        if self.floating() {
            // (a folded card stays folded; its pill is not shown while the sidebar is)
            let in_dock = self.float_dock_mut().find_tab(&Tab::Model).is_some();
            if want && !in_dock && !self.shell.cards.model.collapsed {
                self.add_card(Tab::Model);
            } else if !want && in_dock {
                self.hide_card(Tab::Model);
            }
            return;
        }
        let has = self.dock.find_tab(&Tab::Model).is_some();
        if want && !has {
            // (run 3: split at the root, the panel came back at 0.18 of the whole dock, the
            // agent panel's part included, about 300 instead of 225 points: it goes back beside
            // the 3D view, in the share it had)
            let main = self.dock.main_surface_mut();
            let at = main
                .find_tab(&Tab::View)
                .map_or(NodeIndex::root(), |(n, _)| n);
            let f = self.model_fraction.clamp(0.05, 0.9);
            let _ = main.split_left(at, f, vec![Tab::Model]);
        } else if !want
            && has
            && let Some(found) = self.dock.find_tab(&Tab::Model)
        {
            let main = self.dock.main_surface();
            if found.surface.is_main()
                && let Some(p) = found.node.parent()
                && found.node == p.left()
                && let egui_dock::Node::Horizontal(s) = &main[p]
            {
                self.model_fraction = s.fraction;
            }
            self.dock.remove_tab(found);
        }
    }

    /// The agent panel follows `shell.agent_open` (changed in the settings), and the other way
    /// round when the cross on its tab closed it.
    fn sync_agent_panel(&mut self, after_dock: bool) {
        if self.floating() {
            let has = self.has_panel(Tab::Agent);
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
                        self.remove_card(Tab::Agent);
                    } else {
                        self.add_card(Tab::Agent);
                    }
                }
                self.agent_in_dock = self.has_panel(Tab::Agent);
            }
            return;
        }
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

    /// Whether the window shows the floating layout.
    pub fn floating(&self) -> bool {
        self.shell.layout == Layout::Floating
    }

    /// The rectangle the floating layout's cards are kept in: the 3D view's (the middle of the
    /// window, as last drawn).
    fn card_bounds(&self) -> egui::Rect {
        if let Some(room) = self.cards_placed_for.filter(|r| r.is_positive()) {
            // (the room the cards were last placed in: the view under a sketch's strip)
            room
        } else if self.shell.central.is_positive() {
            self.shell.central
        } else if self.shell.screen.is_positive() {
            self.shell.screen
        } else {
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))
        }
    }

    /// The floating dock, made from the cards kept and the panels the classic dock has.
    pub fn float_dock_mut(&mut self) -> &mut DockState<Tab> {
        if self.float_dock.is_none() {
            let wanted: Vec<Tab> = floating::CARDS
                .into_iter()
                .filter(|t| self.dock.find_tab(t).is_some())
                .collect();
            let view = self.card_bounds();
            self.float_dock = Some(floating::build(&self.shell.cards, view, &wanted));
        }
        self.float_dock.as_mut().expect("made above")
    }

    /// Whether a panel is there in the layout shown (a folded card is there).
    fn has_panel(&mut self, tab: Tab) -> bool {
        if self.floating() {
            self.shell.cards.get(tab).collapsed || self.float_dock_mut().find_tab(&tab).is_some()
        } else {
            self.dock.find_tab(&tab).is_some()
        }
    }

    /// Put a card into the floating dock where it was.
    fn add_card(&mut self, tab: Tab) {
        let view = self.card_bounds();
        let cards = self.shell.cards;
        let dock = self.float_dock_mut();
        if dock.find_tab(&tab).is_none() {
            floating::add_card(dock, tab, &cards, view);
        }
    }

    /// Take a card out of the floating dock (its place and fold are kept).
    fn hide_card(&mut self, tab: Tab) {
        let dock = self.float_dock_mut();
        if let Some(found) = dock.find_tab(&tab) {
            dock.remove_tab(found);
        }
    }

    /// Close a card (and its pill, if it was folded).
    fn remove_card(&mut self, tab: Tab) {
        self.hide_card(tab);
        self.shell.cards.get_mut(tab).collapsed = false;
    }

    /// The layout was changed (in Settings or by `settings.set_look`): the floating dock is made
    /// again from the classic one when it is shown; the classic one is given back what the
    /// floating one had.
    fn follow_layout(&mut self) {
        let now = self.shell.layout;
        if now == self.layout_seen {
            return;
        }
        let was = self.layout_seen;
        self.layout_seen = now;
        if now == Layout::Floating {
            // (made again in the middle, where the view's rectangle is known)
            self.float_dock = None;
            self.cards_placed_for = None;
        } else if was == Layout::Floating {
            for tab in [Tab::Properties, Tab::Agent] {
                let float_has = self.shell.cards.get(tab).collapsed
                    || self
                        .float_dock
                        .as_ref()
                        .is_some_and(|d| d.find_tab(&tab).is_some());
                let has = self.dock.find_tab(&tab).is_some();
                if float_has && !has {
                    let main = self.dock.main_surface_mut();
                    let _ = main.split_right(NodeIndex::root(), 0.76, vec![tab]);
                } else if !float_has
                    && has
                    && let Some(found) = self.dock.find_tab(&tab)
                {
                    self.dock.remove_tab(found);
                }
            }
            self.agent_in_dock = self.dock.find_tab(&Tab::Agent).is_some();
            self.agent_seen = self.shell.agent_open;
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
        if self.shell.capturing.is_some() {
            return;
        }
        // Ctrl+Y is Redo too (as in many programs), unless it has been given to something else
        let ctrl_y = crate::shortcuts::Combo::new(true, false, egui::Key::Y);
        if !self.shell.keys.in_order().iter().any(|(_, c)| *c == ctrl_y)
            && ctx.input_mut(|i| i.consume_key(ctrl_y.modifiers(), ctrl_y.key))
            && let Some(l) = &self.shell.live
        {
            l.redo_step();
        }
        if ctx.egui_wants_keyboard_input() {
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
                // a key with no modifier is a letter when somebody is typing (and a number key
                // is a number while a sketch shape is drawn: a length can be typed)
                let number = crate::sketchinferui::number_key(combo.key)
                    && self.shell.sketch_takes_numbers();
                if (typing || number) && combo.weight() == 0 {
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
            // Esc leaves the help mode ("What is this?") before it closes anything else
            if crate::tips::help_mode(ctx)
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                crate::tips::set_help_mode(ctx, false);
            }
            // Shift+F1: the help mode ("What is this?")
            if !typing && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F1)) {
                let on = crate::tips::help_mode(ctx);
                crate::tips::set_help_mode(ctx, !on);
            }
            if !typing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
                self.shell.run_command("Keyboard shortcuts");
            }
            if !typing
                && !self.shell.modal_open()
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2))
            {
                self.shell.rename_selected();
            }
        }
        // (with a menu or list open, Escape closes that and nothing under it; the list has closed
        // itself by now, so what counts is whether one was open when this pass began)
        let esc = !capturing
            && !self.popup_was_open
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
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
        self.shell.look_tick(&ctx);
        self.follow_layout();
        self.shell.search_tick();
        self.apply_theme(&ctx);
        self.apply_scale(&ctx);
        self.pump_live(&ctx);
        self.history_keys(&ctx);
        if self.spacemouse_on {
            self.spacemouse_on = false;
            self.shell.sm.start(&ctx);
        }
        let puck = self.shell.pump_spacemouse();
        // what the log should show if a menu closes by itself or a tab does not open (BUG-33)
        let popup_open = egui::Popup::is_any_open(&ctx);
        if self.popup_was_open && !popup_open {
            let (esc, down, scroll) = ctx.input(|i| {
                (
                    i.key_pressed(Key::Escape),
                    i.pointer.any_pressed(),
                    i.smooth_scroll_delta != egui::Vec2::ZERO,
                )
            });
            crate::diagnostics::log(&format!(
                "menu closed: escape {esc}, pointer pressed {down}, scrolled {scroll}, \
                 puck messages {puck}, puck connected {}",
                self.shell.sm.connected.is_some()
            ));
        }
        self.popup_was_open = popup_open;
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
        self.shell.materials_ui(&ctx);
        self.shell.section_ui(&ctx);
        self.shell.view_style_ui(&ctx);
        self.shell.measure_ui(&ctx);
        self.shell.mass_ui(&ctx);
        self.shell.sketch_plane_ui(&ctx);
        self.shell.space_window(&ctx);
        self.shell.feature_dialog_ui(&ctx);
        self.shell.ops_ui(&ctx);
        self.shell.more_ui(&ctx);
        self.shell.motion_ui(&ctx);
        self.shell.family_ui(&ctx);
        self.shell.reps_ui(&ctx);
        self.shell.views_ui(&ctx);
        self.shell.look_ui(&ctx);
        self.shell.owncat_ui(&ctx);
        self.shell.assembly_results_ui(&ctx);
        self.shell.note_ui(&ctx);
        self.shell.markup_ui(&ctx);
        self.shell.rules_ui(&ctx);
        self.shell.catalogue_ui(&ctx);
        self.shell.sheet_ui(&ctx);
        self.shell.styles_ui(&ctx);
        self.shell.paramwin_ui(&ctx);
        self.shell.propsui_ui(&ctx);
        self.shell.printfile_ui(&ctx);
        self.shell.slicer_ui(&ctx);
        self.shell.dwgstd_ui(&ctx);
        self.shell.render_ui(&ctx);
        self.shell.display_ui(&ctx);
        self.shell.stress_ui(&ctx);
        self.shell.machine_ui(&ctx);
        self.shell.inspect_ui(&ctx);
        self.shell.print_tick(&ctx);
        self.shell.print_plates_ui(&ctx);
        self.shell.print_support_tick(&ctx);
        self.shell.ops_drive_release(&ctx);
        self.shell.anim_ui(&ctx);
        self.shell.sculpt_ui(&ctx);
        self.shell.settings_ui(&ctx);
        self.shell.customize_ui(&ctx);
        self.shell.quick_paint(&ctx);
        self.shell.about_ui(&ctx);
        self.shell.shortcut_sheet_ui(&ctx);
        self.shell.scripts_ui(&ctx);
        self.shell.filewins_ui(&ctx);
        self.shell.project_ui(&ctx);
        self.shell.print_drawing_ui(&ctx);
        self.shell.rule_form_ui(&ctx);
        self.shell.appearance_ui(&ctx);
        self.open_panels();
        self.shell.search_keys(&ctx);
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
                                .color(crate::theme::tokens_of(ui).warning)
                                .strong(),
                        );
                        let stop = ui.add(
                            egui::Button::new(
                                RichText::new("Stop")
                                    .color(crate::theme::tokens_of(ui).text_on_accent),
                            )
                            .fill(crate::theme::tokens_of(ui).danger),
                        );
                        stop.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                "Stop agent now",
                            )
                        });
                        if crate::tips::on(stop, "agent:Stop agent", "Stop", None).clicked() {
                            live.gate.stop();
                        }
                    });
                });
            }
        }
        let ribbon_panel = if self.floating() {
            egui::Panel::top("ribbon").show(ui, |ui| self.floating_bar(ui))
        } else {
            egui::Panel::top("ribbon").show(ui, |ui| self.classic_bar(ui))
        };
        self.shell.ribbon_rect = ribbon_panel.response.rect;
        self.shell.search_list_ui(&ctx);
        self.status_bar(ui);
        self.middle(ui);
        crate::messages::toasts_ui(&ctx, &mut self.shell);
        crate::messages::list_ui(&ctx, &mut self.shell);
        // the keyboard focus ring, on top of what was drawn this frame
        crate::theme::paint::focus_ring(&ctx, &crate::theme::tokens(&ctx));
        // the help mode ("What is this?"): the sheet that takes the click, and the explanation
        crate::tips::help_overlay(&ctx);
    }

    /// The classic layout's ribbon: the quick-access bar, the line tabs, the groups.
    fn classic_bar(&mut self, ui: &mut egui::Ui) {
        {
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
                crate::selectmore::quick_controls(
                    ui,
                    &mut self.shell.select_filter,
                    &mut self.shell.select_more.box_mode,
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
            let tabs = self.ribbon_tabs(ui.ctx());
            let mut more_pressed = None;
            // the room the ribbon's groups have: the window from the left of this panel to its
            // right edge, less the pinned group (it is reserved first, so nothing is under it)
            let ribbon_left = ui.max_rect().left();
            let ribbon_right = ui.ctx().content_rect().right() - 8.0;
            let pin_now = ribbon::pinned_width(ui, tabs[self.shell.ribbon_tab], self.shell.edition);
            let ribbon_room = (ribbon_right - ribbon_left - pin_now - 4.0).max(60.0);
            // a tab wider than the window (the interface at 200 %): all its buttons are in a
            // menu here too, inside the window
            let tab_name = tabs[self.shell.ribbon_tab];
            let edition = self.shell.edition;
            let window = ui.ctx().content_rect();
            // (on Home the ribbon shows only a few groups: nothing goes to "More buttons")
            let overflow =
                !self.shell.home && ribbon::tab_overflows(ui, tab_name, edition, ribbon_room);
            // the tabs end before "More buttons" (its room is kept first) and the window's edge:
            // their padding shrinks to fit, and when even the least does not, they wrap
            let more_w = ribbon::more_button_width(ui);
            let tabs_room = window.right()
                - 6.0
                - ribbon_left
                - if overflow {
                    more_w + crate::theme::space::MD
                } else {
                    0.0
                };
            let tab_font = egui::FontId::proportional(size::CAPTION);
            let tab_widths: Vec<f32> = ribbon::tab_order(&tabs)
                .into_iter()
                .filter(|i| {
                    !(self.shell.edition == ribbon::Edition::Basic
                        && ribbon::tab_is_advanced(tabs[*i]))
                })
                .map(|i| {
                    ui.painter()
                        .layout_no_wrap(tabs[i].to_owned(), tab_font.clone(), Color32::WHITE)
                        .size()
                        .x
                })
                .collect();
            // (two points short of the room: an exact fit would wrap on a rounding)
            let (tab_pad, _) =
                ribbon::tab_padding(&tab_widths, crate::theme::space::XS, tabs_room - 2.0);
            let strip_size = egui::vec2(tabs_room.max(60.0), size::TAB_STRIP - 2.0);
            let strip = ui
                .allocate_ui(strip_size, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = crate::theme::space::XS;
                        for i in ribbon::tab_order(&tabs) {
                            let key = &tabs[i];
                            if self.shell.edition == ribbon::Edition::Basic
                                && ribbon::tab_is_advanced(key)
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
                                + 2.0 * tab_pad;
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
                            // line tabs: the chosen one is underlined in the accent, the others lie
                            // flat and get the hover ground under the pointer
                            let t = crate::theme::tokens_of(ui);
                            if selected {
                                crate::theme::paint::underline(ui.painter(), rect, &t);
                            } else if r.hovered() {
                                ui.painter()
                                    .rect_filled(rect, crate::theme::radius::SM, t.hover);
                            }
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                *name,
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
                                self.shell.ribbon_tab = i;
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(egui::Id::new("ribbon-tab-clicked"), true)
                                });
                            }
                        }
                    })
                })
                .response
                .rect;
            // the first row of the tab strip (the only one unless the tabs wrapped), as wide as
            // its tabs
            let row = egui::Rect::from_min_size(
                strip.min,
                egui::vec2(strip.width(), size::TAB_STRIP - 2.0),
            );
            {
                // the prompt for the next click of a sketch, at the right end of the tab strip
                // (painted, so it is not a second control of the same name as the line under the
                // canvas)
                if tab_name == "Sketch"
                    && !overflow
                    && let Some(e) = &self.shell.sketch
                {
                    let font = egui::FontId::proportional(size::CAPTION);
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
                    // at the right edge of the window, whatever the width of the panel is, on the
                    // first row of the tabs, in the room they left for it (a child of its own:
                    // the strip under it is already laid out)
                    let place = egui::Rect::from_min_max(
                        egui::pos2(window.right() - 6.0 - more_w, row.top()),
                        egui::pos2(window.right() - 6.0, row.bottom()),
                    );
                    let mut more_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(place)
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    more_pressed = ribbon::more_menu(
                        &mut more_ui,
                        &mut self.shell.icons,
                        tab_name,
                        edition,
                        &look,
                        window.height(),
                        ribbon_room,
                    );
                }
            }
            if let Some(pressed) = more_pressed {
                self.shell
                    .ribbon_press(tabs[self.shell.ribbon_tab], pressed);
            }
            ui.separator();
            let tab = tabs[self.shell.ribbon_tab];
            self.ribbon_groups(ui, tab, ribbon_left, ribbon_right, ribbon_room);
        }
    }

    /// The tabs of the document in front (the Print tab when it is shown, the Sketch tab while a
    /// sketch is open), with the tab in front kept to one of them.
    fn ribbon_tabs(&mut self, ctx: &egui::Context) -> Vec<&'static str> {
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
        crate::ribboncustom::publish(&self.shell.ribbon_custom);
        let clicked: bool = ctx
            .data_mut(|d| d.remove_temp(egui::Id::new("ribbon-tab-clicked")))
            .unwrap_or(false);
        if self.tab_seen != usize::MAX && self.shell.ribbon_tab != self.tab_seen && !clicked {
            crate::diagnostics::log(&format!(
                "ribbon tab went from {} to {} with no click (sketching {}, start screen {})",
                tabs.get(self.tab_seen).copied().unwrap_or("?"),
                tabs[self.shell.ribbon_tab],
                self.shell.ribbon_before_sketch.is_some(),
                self.shell.home
            ));
        }
        self.tab_seen = self.shell.ribbon_tab;
        // the Everyday tools edition has no Sculpt tab: go to 3D Model instead
        if self.shell.edition == ribbon::Edition::Basic
            && ribbon::tab_is_advanced(tabs[self.shell.ribbon_tab])
        {
            self.shell.ribbon_tab = 1;
        }
        ribbon::note_content(ctx, (self.shell.ribbon_tab, sketching));
        tabs
    }

    /// The groups of the ribbon tab `tab`: those that fit, whole, from the left; the pinned group
    /// at the right edge.
    fn ribbon_groups(
        &mut self,
        ui: &mut egui::Ui,
        tab: &'static str,
        ribbon_left: f32,
        ribbon_right: f32,
        ribbon_room: f32,
    ) {
        {
            // the ribbon itself: it scrolls sideways when the window is too narrow for it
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
            self.shell.ribbon_groups_top = top;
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
                        if self.shell.home {
                            // Home: only what works without a document, and a line for the rest
                            ribbon::show_home_groups(ui, &mut self.shell.icons, tab, edition, &look)
                        } else {
                            ribbon::show_groups(
                                ui,
                                &mut self.shell.icons,
                                tab,
                                edition,
                                &look,
                                ribbon_room,
                            )
                        }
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
        }
    }

    /// The floating layout's top bar (`topbar.rs`) and the groups of the ribbon under it (on Home
    /// only those that work without a document).
    fn floating_bar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 2.0);
        let tabs = self.ribbon_tabs(ui.ctx());
        let edition = self.shell.edition;
        let ribbon_left = ui.max_rect().left();
        let ribbon_right = ui.ctx().content_rect().right() - 8.0;
        let tab_now = tabs[self.shell.ribbon_tab];
        let pin_now = ribbon::pinned_width(ui, tab_now, edition);
        let ribbon_room = (ribbon_right - ribbon_left - pin_now - 4.0).max(60.0);
        let overflow = !self.shell.home && ribbon::tab_overflows(ui, tab_now, edition, ribbon_room);
        // the widths the tabs and the tools took last frame decide what goes on the first row
        let tabs_id = egui::Id::new("topbar-tabs-width");
        let tools_id = egui::Id::new("topbar-tools-width");
        let tabs_w: f32 = ui.ctx().data(|d| d.get_temp(tabs_id)).unwrap_or(0.0);
        let tools_w: Option<f32> = ui.ctx().data(|d| d.get_temp(tools_id));
        let more_w = if overflow { 130.0 } else { 0.0 };
        let field_least = 120.0;
        // the search (and More buttons) at the right of a row
        let side = more_w + field_least + 24.0;
        let avail = ui.available_width();
        let tools_w_or = tools_w.unwrap_or(f32::INFINITY);
        // where things go: everything on one row; the tools on a second; or, when even the tabs
        // and the search do not share a row, the tabs alone on the first and the search with the
        // tools (or above them) under it
        let place = if avail >= tabs_w + side + tools_w_or + 12.0 {
            TopBar::OneRow
        } else if avail >= tabs_w + side {
            TopBar::ToolsUnder
        } else if avail >= tools_w_or + side + 12.0 {
            TopBar::SearchUnder
        } else {
            TopBar::ThreeRows
        };
        let wordmark = place == TopBar::OneRow
            && avail
                >= tabs_w
                    + side
                    + tools_w_or
                    + 12.0
                    + crate::brand::WORDMARK_BAR_WIDTH
                    + 13.0
                    + crate::cmdsearch::FIELD_W
                    - field_least;
        let mut more_pressed = None;
        let mut right_side = |app: &mut App, ui: &mut egui::Ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let room = ui.available_width() - more_w - 8.0;
                let w = crate::cmdsearch::FIELD_W.min(room).max(80.0);
                app.shell.search_field(ui, w);
                if overflow {
                    let window = ui.ctx().content_rect();
                    let looks = app.shell.ribbon_looks(tab_now);
                    let lit = app.shell.tools_in_use(tab_now);
                    let look = |label: &str| {
                        let mut l = looks.get(label).cloned().unwrap_or_default();
                        l.selected |= lit.contains(&label);
                        l
                    };
                    more_pressed = ribbon::more_menu(
                        ui,
                        &mut app.shell.icons,
                        tab_now,
                        edition,
                        &look,
                        window.height(),
                        ribbon_room,
                    );
                }
                if ui.available_width() > 90.0 {
                    app.shell.topbar_title(ui);
                }
            });
        };
        let tools = |app: &mut App, ui: &mut egui::Ui| {
            let x1 = ui.min_rect().right();
            app.shell.topbar_tools(ui);
            let w = ui.min_rect().right() - x1;
            ui.ctx().data_mut(|d| d.insert_temp(tools_id, w));
        };
        ui.horizontal(|ui| {
            ui.set_min_height(crate::topbar::ROW);
            if wordmark {
                crate::brand::wordmark_small(ui);
                ui.add_space(5.0);
            }
            let x0 = ui.min_rect().right();
            self.shell.topbar_tabs(ui, &tabs);
            let w = ui.min_rect().right() - x0;
            ui.ctx().data_mut(|d| d.insert_temp(tabs_id, w));
            if place == TopBar::OneRow {
                ui.separator();
                tools(self, ui);
            }
            if matches!(place, TopBar::OneRow | TopBar::ToolsUnder) {
                right_side(self, ui);
            }
        });
        match place {
            TopBar::OneRow => {}
            TopBar::ToolsUnder => {
                ui.horizontal(|ui| {
                    ui.set_min_height(26.0);
                    tools(self, ui);
                });
            }
            TopBar::SearchUnder => {
                ui.horizontal(|ui| {
                    ui.set_min_height(26.0);
                    tools(self, ui);
                    right_side(self, ui);
                });
            }
            TopBar::ThreeRows => {
                ui.horizontal(|ui| {
                    ui.set_min_height(26.0);
                    right_side(self, ui);
                });
                ui.horizontal(|ui| {
                    ui.set_min_height(26.0);
                    tools(self, ui);
                });
            }
        }
        if let Some(pressed) = more_pressed {
            self.shell.ribbon_press(tab_now, pressed);
        }
        // Home shows the groups that work without a document (and a line for the rest), as the
        // classic layout does: the tabs of the top bar must do something there
        {
            ui.add_space(crate::theme::space::SM);
            let tab = tabs[self.shell.ribbon_tab];
            // each group on a card of its own (the C design): painted under them, it moves nothing
            let tray = ui.painter().add(egui::Shape::Noop);
            ribbon::cards_round_groups(ui.ctx());
            self.ribbon_groups(ui, tab, ribbon_left, ribbon_right, ribbon_room);
            let t = crate::theme::tokens_of(ui);
            let groups = ribbon::group_rects(ui.ctx());
            ui.painter().set(tray, floating::tray_shape(&t, &groups));
            // the cards reach further below the groups than above: room for that in the bar
            ui.add_space(floating::CARD_BOTTOM_PAD - floating::TRAY_PAD);
        }
    }

    /// The status bar: the last message at the left, the interface size, the units and what is
    /// under the pointer at the right.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status").show(ui, |ui| {
            // the right side (units, interface size, the body under the pointer) keeps its room;
            // a long message on the left is shortened with "..." instead of running under it
            self.shell.messages_sync();
            let sev = self
                .shell
                .msgs
                .latest()
                .map_or(crate::messages::Severity::Info, |m| m.severity);
            let status = self.shell.status.clone();
            let mut status_clicked = false;
            let counts = self.shell.msgs.counts();
            let mut count_clicked = false;
            egui::Sides::new().shrink_left().truncate().show(
                ui,
                |ui| {
                    // the problems there are now (a mark and a number each), then the message
                    count_clicked = crate::messages::problem_count(ui, counts);
                    status_clicked = crate::messages::status_line(ui, sev, &status);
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
                    // the unit the document shows its lengths in (`document.set_units`)
                    let unit = shell
                        .docs
                        .get(shell.active)
                        .map_or("mm", |d| d.units.symbol());
                    ui.label(RichText::new(unit).weak().size(size::CAPTION));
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
                    // "What is this?": the help mode, a click on a control explains it
                    let helping = crate::tips::help_mode(ui.ctx());
                    if ribbon::icon_button(
                        ui,
                        &mut self.shell.icons,
                        "help",
                        crate::tips::HELP_KEY,
                        true,
                    )
                    .clicked()
                    {
                        crate::tips::set_help_mode(ui.ctx(), !helping);
                    }
                },
            );
            if count_clicked {
                self.shell.msgs.open = true;
                self.shell.msgs.view = crate::messages::View::Problems;
            } else if status_clicked {
                self.shell.msgs.open = !self.shell.msgs.open;
                self.shell.msgs.view = crate::messages::View::History;
            }
        });
    }

    /// The middle of the window: Home, or the docks round the 3D view.
    fn middle(&mut self, ui: &mut egui::Ui) {
        if self.floating() && !self.shell.home {
            let fill = ui.visuals().panel_fill;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(fill))
                .show(ui, |ui| self.floating_middle(ui));
            return;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            self.shell.central = ui.max_rect();
            self.shell.screen = ui.ctx().content_rect();
            if self.shell.home {
                self.shell.home_ui(ui);
                return;
            }
            // the docks are surfaces (`theme` `surface`), not windows: egui_dock takes its tab
            // and body fills from `window_fill`, so it is given the panel's; the body keeps the
            // margin it had before the theme's larger window margin
            let mut style = dock_style(ui.style(), &crate::theme::tokens_of(ui));
            style.separator.extra = PANEL_MIN;
            let in_front: Vec<Tab> = self
                .dock
                .iter_leaves()
                .filter_map(|(_, l)| l.tabs.get(l.active.0).copied())
                .collect();
            self.sync_agent_panel(false);
            // the Print tab: the sidebar at the left, in place of the Model panel (the Objects
            // tree is its list of bodies)
            let side = self.shell.print_sidebar_wanted();
            if !side {
                self.sync_print_right(false);
            }
            self.sync_model_panel(!side);
            if side {
                self.sync_print_right(true);
            }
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
            let middle = ui.available_rect_before_wrap();
            DockArea::new(&mut self.dock)
                .style(style)
                .show_close_buttons(true)
                .window_bounds(middle)
                .show_inside(ui, &mut Viewer(&mut self.shell, in_front, false));
            crate::paneldock::tidy_windows(
                ui.ctx(),
                &mut self.dock,
                middle,
                &mut self.windows_seen,
            );
            self.sync_agent_panel(true);
            // what was dragged where is kept, once the pointer lets go (not while the Print
            // sidebar has taken the Model panel's place)
            if !side && !ui.input(|i| i.pointer.any_down()) {
                let now = crate::paneldock::to_json(ui.ctx(), &self.dock);
                // noted when the person let go of something, or a panel came, went or moved:
                // not when the window's size alone nudged a width
                let let_go = ui.input(|i| i.pointer.any_released());
                if self.panels_seen.as_ref().is_some_and(|was| {
                    *was != now
                        && (let_go || crate::paneldock::shape(was) != crate::paneldock::shape(&now))
                }) {
                    self.shell.panels = now.clone();
                }
                self.panels_seen = Some(now);
            }
        });
    }

    /// The floating layout's middle: the 3D view to the edges, the cards over it (windows of the
    /// floating dock, kept inside the view), their fold buttons and the pills of folded cards.
    fn floating_middle(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.shell.central = ui.max_rect();
        let _ = self.float_dock_mut();
        self.shell.screen = ctx.content_rect();
        let t = crate::theme::tokens_of(ui);
        self.sync_agent_panel(false);
        let side = self.shell.print_sidebar_wanted();
        if !side {
            self.sync_print_right(false);
        }
        self.sync_model_panel(!side);
        if side {
            self.sync_print_right(true);
        }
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
        let view = ui.available_rect_before_wrap();
        let spacing = ui.spacing().clone();
        let bounds = floating::card_room(view, floating::top_band(&self.shell, &spacing, view));
        let (frame_style, mut style) = floating::card_styles(ui.style(), &t);
        style.separator.extra = PANEL_MIN;
        let _ = self.float_dock_mut();
        let dock = self.float_dock.as_mut().expect("made above");
        let in_front: Vec<Tab> = dock
            .iter_leaves()
            .filter_map(|(_, l)| l.tabs.get(l.active.0).copied())
            .collect();
        ui.scope(|ui| {
            *ui.style_mut() = frame_style;
            DockArea::new(dock)
                .id(egui::Id::new("floating-dock"))
                .style(style)
                .show_close_buttons(true)
                .hidable_tab_bars(true)
                .window_bounds(bounds)
                .show_leaf_collapse_buttons(false)
                .show_leaf_close_all_buttons(false)
                .show_inside(ui, &mut Viewer(&mut self.shell, in_front, true));
        });
        floating::hide_view_bar(dock);
        // the cards keep under what is drawn at the top of the view (a sketch's strip)
        let room = floating::card_room(view, floating::top_band(&self.shell, &spacing, view));
        // (whether the view is too small for open cards is told without the Sculpt tab's brush
        // bar: the bar is over the view all the time the tab is in front, and a few points more
        // or less of it, in the frames after a layout switch, folded a card for good)
        let fold_room = if self.shell.sculpt_bar_shown(self.shell.active) {
            view
        } else {
            room
        };
        floating::fold_in_small_view(dock, &mut self.shell.cards, fold_room);
        if !ctx.input(|i| i.pointer.any_down()) {
            floating::follow_view(dock, &self.shell.cards, &mut self.cards_placed_for, room);
        }
        floating::keep_cards_inside(&ctx, dock, room, &self.shell.cards);
        floating::read_back(&ctx, dock, &mut self.shell.cards);
        floating::note_on_screen(&ctx, dock, &mut self.shell.cards);
        if let Some(tabs) = floating::collapse_buttons(&ctx, dock) {
            for tab in tabs {
                if let Some(found) = dock.find_tab(&tab) {
                    dock.remove_tab(found);
                }
                self.shell.cards.get_mut(tab).collapsed = true;
            }
        }
        let shown: Vec<Tab> = floating::CARDS
            .into_iter()
            .filter(|t| self.shell.cards.get(*t).collapsed)
            .filter(|t| *t != Tab::Model || !side)
            .collect();
        let pressed = floating::pills(&ctx, &self.shell.cards, room, &shown);
        floating::note_pills(&ctx, &shown, &mut self.shell.cards);
        if let Some(tab) = pressed {
            floating::open_from_pill(&mut self.shell.cards, tab, room);
            self.add_card(tab);
        }
        self.sync_agent_panel(true);
    }
}

/// The dock's look: a flat strip on the surface with no frames or outlines, the tab in front
/// merged with its body, the hairline under the others, the separators as hairlines. (The
/// underline under the tab in front is painted by the tab viewer, `on_tab_button`.)
pub fn dock_style(egui_style: &egui::Style, t: &crate::theme::Tokens) -> Style {
    // the docks are surfaces (`theme` `surface`), not windows: egui_dock takes its tab and body
    // fills from `window_fill`, so it is given the panel's
    let mut docked = egui_style.clone();
    docked.visuals.window_fill = docked.visuals.panel_fill;
    let mut style = Style::from_egui(&docked);
    let flat = |bg: Color32, ink: Color32| egui_dock::TabInteractionStyle {
        outline_color: Color32::TRANSPARENT,
        corner_radius: egui::CornerRadius::ZERO,
        bg_fill: bg,
        text_color: ink,
    };
    style.main_surface_border_stroke = egui::Stroke::NONE;
    style.main_surface_border_rounding = egui::CornerRadius::ZERO;
    style.tab_bar.bg_fill = t.surface;
    style.tab_bar.hline_color = t.border;
    style.tab_bar.corner_radius = egui::CornerRadius::ZERO;
    style.tab.active = flat(t.surface, t.text_strong);
    style.tab.focused = flat(t.surface, t.text_strong);
    style.tab.active_with_kb_focus = flat(t.surface, t.text_strong);
    style.tab.focused_with_kb_focus = flat(t.surface, t.text_strong);
    style.tab.inactive = flat(t.surface, t.text);
    style.tab.inactive_with_kb_focus = flat(t.surface, t.text);
    style.tab.hovered = flat(t.hover, t.text_strong);
    style.tab.hline_below_active_tab_name = false;
    style.tab.tab_body.bg_fill = t.surface;
    style.tab.tab_body.stroke = egui::Stroke::NONE;
    style.tab.tab_body.corner_radius = egui::CornerRadius::ZERO;
    // the body keeps the margin it had before the theme's larger window margin
    style.tab.tab_body.inner_margin = egui::Margin::same(6);
    style.separator.color_idle = t.border;
    style.separator.color_hovered = t.border_strong;
    style.separator.color_dragged = t.accent;
    style
}

//! The command search of the floating layout's top bar (phase 7): a text field (Ctrl+K) that finds
//! any button by its label, its tip and the registry command it sends, and the registry commands no
//! button stands for, with the same list and order as the agent's `commands.search`
//! (`sf_core::cmdsearch`: one [`entries`] and one [`search`] for both).
//!
//! A result shows its label, where it is (tab and group), its key and its short tip. Up and Down
//! choose, Enter runs the chosen one as its button would (`Shell::ribbon_press`), Escape closes
//! the list. A result that cannot run now is grey and says why (`Shell::why_grey`, the reason of
//! `Needs`); a registry command that needs to be told more is not run from here.

use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Id, Key, Modifiers, Order, Rect, Sense, WidgetInfo, WidgetType, pos2, text::LayoutJob,
    text::TextWrapping, vec2,
};
use serde_json::json;
use sf_core::cmdsearch::{Entry, entries, search};
use sf_core::command::CommandSpec;

use crate::ribbon;
use crate::shell::Shell;
use crate::theme::{self, radius, space};

/// The tip keys of the search's controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 2] = ["topbar:Search commands", "topbar:Search result"];

/// The accessibility name of the field and its placeholder.
pub const FIELD: &str = "Search commands";

/// How many results the list shows.
pub const LIMIT: usize = 10;

/// The width of the field, in points, when the top bar has room.
pub const FIELD_W: f32 = 220.0;

/// The height of one result.
const ROW_H: f32 = 40.0;

/// The id of the text field.
pub fn field_id() -> Id {
    Id::new("command-search-field")
}

/// The accessibility name of a result's row.
pub fn row_label(label: &str) -> String {
    format!("Run {label}")
}

/// What the search keeps between frames.
#[derive(Debug, Default)]
pub struct Search {
    pub query: String,
    /// The result Enter runs (an index into the results).
    pub chosen: usize,
    /// The list is shown.
    pub open: bool,
    /// Ctrl+K was pressed: the field takes the keyboard at its next frame.
    pub focus_now: bool,
    /// The registry's commands, as the session has them (fetched once).
    pub catalog: Arc<Mutex<Option<Vec<CommandSpec>>>>,
    /// What the session was last given (the edition and whether the Print tab is shown).
    pub linked: Option<(ribbon::Edition, bool)>,
    /// The field and the list, last frame (a click outside both closes the list).
    pub field_rect: Option<Rect>,
    pub list_rect: Option<Rect>,
}

impl Shell {
    /// The window's buttons, each once: every tab of a part and of an assembly (and Print when it
    /// is shown), every group of the edition, the buttons and the entries under their arrows.
    pub fn window_actions(&self) -> Vec<Entry> {
        let mut tabs: Vec<&str> = ribbon::tabs_for(false);
        for t in ribbon::tabs_for(true) {
            if !tabs.contains(&t) {
                tabs.push(t);
            }
        }
        if self.show_print {
            tabs.push(crate::printui::TAB);
        }
        let mut out: Vec<Entry> = Vec::new();
        let mut add = |label: &str, key: &str, tab: &str, place: String| {
            if out.iter().any(|e| e.label == label) {
                return;
            }
            let registry = match crate::actions::action(label) {
                Some(crate::actions::Do::Command { name, .. }) => Some(name.to_owned()),
                _ => None,
            };
            out.push(Entry {
                label: label.to_owned(),
                place,
                tip: crate::tips_data::tip(key).map_or_else(String::new, |(s, _)| s.to_owned()),
                key: self.keys.get(label).map(crate::shortcuts::Combo::text),
                registry,
                window: true,
                tab: tab.to_owned(),
                needs_more: false,
            });
        };
        for tab in tabs {
            if self.edition == ribbon::Edition::Basic && ribbon::tab_is_advanced(tab) {
                continue;
            }
            for g in ribbon::edition_groups_plain(tab, self.edition) {
                for it in &g.items {
                    add(it.label, it.key, tab, format!("{tab} > {}", g.name));
                    for (e, _) in ribbon::drops(it) {
                        add(
                            e,
                            ribbon::drop_entry_key(e),
                            tab,
                            format!("{tab} > {} > {}", g.name, it.label),
                        );
                    }
                }
            }
        }
        out
    }

    /// Everything the search can find now: the window's buttons, then the registry's commands no
    /// button stands for.
    pub fn search_list(&self) -> Vec<Entry> {
        let specs = self
            .search
            .catalog
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_default();
        entries(&self.window_actions(), &specs)
    }

    /// The results for what is typed.
    pub fn search_results(&self) -> Vec<Entry> {
        search(&self.search_list(), &self.search.query, LIMIT)
    }

    /// Why a result cannot run now (none: it can).
    pub fn search_why(&self, e: &Entry) -> Option<String> {
        if e.window {
            return self.why_grey(&e.label);
        }
        if self.live.is_none() {
            return Some("Needs the session".into());
        }
        e.needs_more
            .then(|| "Needs more than a click: ask the agent, or use its window".into())
    }

    /// Run a result as its button would.
    pub fn search_run(&mut self, e: &Entry) {
        if let Some(why) = self.search_why(e) {
            self.status = format!("{}: {why}", e.label);
            return;
        }
        if e.window {
            let tab = e.tab.clone();
            self.ribbon_press(&tab, &e.label);
        } else if let (Some(l), Some(name)) = (&self.live, &e.registry) {
            l.command(name, json!({}));
            self.status = format!("{name}...");
        }
    }

    /// Give the session the window's buttons (for `commands.search`) and take the registry's
    /// commands, once and again when the edition or the Print tab changes.
    pub fn search_tick(&mut self) {
        let now = (self.edition, self.show_print);
        let Some(live) = &self.live else {
            return;
        };
        if self.search.linked == Some(now) {
            return;
        }
        self.search.linked = Some(now);
        let list = self.window_actions();
        let catalog = self.search.catalog.clone();
        live.background(move |host| {
            // the registry's own list: the session's copy is only attached when a command has run,
            // and a window that starts on Home has run none yet (its copy is then empty)
            let specs = host.run(move |s, r| {
                sf_core::cmdsearch::install(s, list);
                r.specs().to_vec()
            });
            if let Some(specs) = specs {
                *catalog
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(specs);
            }
        });
    }

    /// The keys of the search, before anything else has them: Ctrl+K takes the field; while the
    /// field has the keyboard, Up and Down choose, Enter runs, Escape closes.
    pub fn search_keys(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.search.focus_now = true;
            self.search.open = true;
            return;
        }
        let focused = ctx.memory(|m| m.has_focus(field_id()));
        if !focused && !self.search.open {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.search.open = false;
            self.search.query.clear();
            ctx.memory_mut(|m| m.surrender_focus(field_id()));
            return;
        }
        if !focused {
            return;
        }
        let results = self.search_results();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) && !results.is_empty()
        {
            self.search.chosen = (self.search.chosen + 1).min(results.len() - 1);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            self.search.chosen = self.search.chosen.saturating_sub(1);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            && let Some(e) = results.get(self.search.chosen.min(results.len().saturating_sub(1)))
        {
            let e = e.clone();
            self.search_close(ctx);
            self.search_run(&e);
        }
    }

    fn search_close(&mut self, ctx: &egui::Context) {
        self.search.open = false;
        self.search.query.clear();
        self.search.chosen = 0;
        ctx.memory_mut(|m| m.surrender_focus(field_id()));
    }

    /// The field, `width` wide.
    pub fn search_field(&mut self, ui: &mut egui::Ui, width: f32) -> egui::Response {
        let before = self.search.query.clone();
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.search.query)
                .id(field_id())
                .hint_text(FIELD)
                .desired_width(width),
        );
        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, FIELD));
        if std::mem::take(&mut self.search.focus_now) {
            r.request_focus();
        }
        if r.gained_focus() || self.search.query != before {
            self.search.open = true;
            if self.search.query != before {
                self.search.chosen = 0;
            }
        }
        self.search.field_rect = Some(r.rect);
        crate::tips::on(r, TIP_KEYS[0], FIELD, None)
    }

    /// The classic layout has no field in its bar: Ctrl+K opens this small card at the top of the
    /// window with the same field, and the list hangs under it as in the floating layout.
    fn search_overlay(&mut self, ctx: &egui::Context) {
        if !self.search.open {
            self.search.field_rect = None;
            return;
        }
        let screen = ctx.content_rect();
        let width = 420.0_f32.min(screen.width() - 2.0 * space::MD);
        let left = screen.center().x - width / 2.0;
        let top = self.ribbon_rect.bottom().max(screen.top() + 48.0);
        egui::Area::new(Id::new("command-search-overlay"))
            .order(Order::Foreground)
            .fixed_pos(pos2(left, top + space::SM))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let inner = width - 2.0 * f32::from(ui.style().spacing.menu_margin.left);
                    self.search_field(ui, inner);
                });
            });
    }

    /// The list of results under the field, while it is open and something is typed.
    pub fn search_list_ui(&mut self, ctx: &egui::Context) {
        if self.layout == theme::Layout::Classic {
            self.search_overlay(ctx);
        }
        let Some(field) = self.search.field_rect else {
            return;
        };
        // a click outside the field and the list closes it
        if self.search.open && ctx.input(|i| i.pointer.any_pressed()) {
            let at = ctx.input(|i| i.pointer.interact_pos());
            let inside = at.is_some_and(|p| {
                field.contains(p) || self.search.list_rect.is_some_and(|l| l.contains(p))
            });
            if !inside {
                self.search.open = false;
            }
        }
        if !self.search.open || self.search.query.trim().is_empty() {
            self.search.list_rect = None;
            return;
        }
        let t = theme::tokens(ctx);
        let results = self.search_results();
        let screen = ctx.content_rect();
        let width = 420.0_f32.min(screen.width() - 2.0 * space::MD);
        let left = (field.right() - width).clamp(screen.left() + space::MD, screen.right() - width);
        let mut run = None;
        let shown = egui::Area::new(Id::new("command-search-list"))
            .order(Order::Foreground)
            .fixed_pos(pos2(left, field.bottom() + space::SM))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width - 2.0 * f32::from(ui.style().spacing.menu_margin.left));
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if results.is_empty() {
                        ui.label(egui::RichText::new("No command found").color(t.text_muted));
                        return;
                    }
                    let chosen = self.search.chosen.min(results.len() - 1);
                    for (i, e) in results.iter().enumerate() {
                        let why = self.search_why(e);
                        let (rect, r) = ui
                            .allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                        let name = row_label(&e.label);
                        let on = why.is_none();
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::Button, on, i == chosen, &name)
                        });
                        if i == chosen || r.hovered() {
                            ui.painter().rect_filled(rect, radius::SM, t.raised);
                        }
                        if i == chosen {
                            theme::paint::accent_mark(ui.painter(), rect, &t);
                        }
                        let inner = rect.shrink2(vec2(space::MD + space::XS, space::XS));
                        let body = egui::TextStyle::Body.resolve(ui.style());
                        let small = egui::TextStyle::Small.resolve(ui.style());
                        // the key at the right, the label before it, then the place and the tip
                        let mut right = inner.right();
                        if let Some(k) = &e.key {
                            let g =
                                ui.painter()
                                    .layout_no_wrap(k.clone(), small.clone(), t.text_muted);
                            right -= g.size().x;
                            ui.painter()
                                .galley(pos2(right, inner.top() + 2.0), g, t.text_muted);
                            right -= space::MD;
                        }
                        // (a grey result keeps readable words: its second line says why it cannot run)
                        let ink = if on { t.text_strong } else { t.text_muted };
                        let g = elided(ui, &e.label, body, ink, (right - inner.left()).max(10.0));
                        ui.painter().galley(inner.left_top(), g, ink);
                        let second = match &why {
                            Some(w) => format!("{} - {w}", e.place),
                            None if e.tip.is_empty() => e.place.clone(),
                            None => format!("{} - {}", e.place, e.tip),
                        };
                        let g = elided(ui, &second, small, t.text_muted, inner.width());
                        let at = pos2(inner.left(), inner.bottom() - g.size().y);
                        ui.painter().galley(at, g, t.text_muted);
                        let r = crate::tips::on(r, TIP_KEYS[1], &e.label, why.as_deref());
                        if r.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                            self.search.chosen = i;
                        }
                        if r.clicked() {
                            run = Some(e.clone());
                        }
                    }
                });
            });
        self.search.list_rect = Some(shown.response.rect);
        if let Some(e) = run {
            self.search_close(ctx);
            self.search_run(&e);
        }
    }
}

/// A line of text cut with "..." to `width`.
fn elided(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    colour: egui::Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, colour);
    job.wrap = TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

//! The Customize window: every key and the ribbon in one place. The Keys page lists the actions
//! with their keys (click a key, press the new one; a key another action has is refused and the
//! window says which; each key and all of them can be put back) and lets a key be given to any
//! command of the ribbon. The Ribbon page shows or hides each command and builds the Quick
//! access group. Everything is kept in the settings file; "Restore the ribbon" and "Reset all
//! keys" bring back what the program came with.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};

use crate::ribboncustom::{self, MAX_QUICK, PROTECTED};
use crate::shell::Shell;
use crate::shortcuts::ACTIONS;
use crate::theme::space;

/// The tip keys of this window's controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 11] = [
    "Customize",
    "customize:Page Keys",
    "customize:Page Ribbon",
    "customize:Find",
    "customize:Tab",
    "customize:Show",
    "customize:Quick add",
    "customize:Quick remove",
    "customize:Quick earlier",
    "customize:Quick later",
    "customize:Restore",
];

/// How many rows a search of the commands shows at most.
const MAX_ROWS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Keys,
    Ribbon,
}

#[derive(Debug, Default)]
pub struct CustomizeUi {
    pub open: bool,
    pub page: Page,
    /// The words the commands are searched for, on the Keys page and on the Ribbon page.
    pub find_keys: String,
    pub find_ribbon: String,
    /// The tab of the Ribbon page (0: all of them).
    pub tab: usize,
    /// What the last change did, or why it was refused.
    pub note: String,
}

fn matches(label: &str, find: &str) -> bool {
    let f = find.trim().to_lowercase();
    f.is_empty() || label.to_lowercase().contains(&f)
}

impl Shell {
    pub fn customize_ui(&mut self, ctx: &egui::Context) {
        if !self.customize.open {
            return;
        }
        self.capture_key(ctx);
        let screen = ctx.content_rect();
        let keep = self.under_ribbon_room(screen, 320.0);
        let width = 520.0_f32.min(screen.width() - 40.0).max(240.0);
        let head = crate::dialogshell::Head::new("Customize")
            .purpose(crate::dialogshell::purpose_of("Customize"))
            .closable();
        let win = egui::Window::new("Customize")
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(keep.center())
            .constrain_to(keep)
            .resizable(false);
        let room = (keep.height() * 0.85 - 190.0).max(120.0);
        let shown = crate::dialogshell::show(ctx, egui::Id::new("Customize"), win, &head, |ui| {
            ui.set_width(width);
            self.customize_pages(ui);
            egui::ScrollArea::vertical()
                .id_salt("customize-scroll")
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| match self.customize.page {
                    Page::Keys => self.customize_keys(ui),
                    Page::Ribbon => self.customize_ribbon(ui),
                });
            crate::dialogshell::footer(ui, Some("Changes are kept for the next time."), |_| {});
        });
        if shown.closed {
            self.customize.open = false;
            self.capturing = None;
        }
    }

    fn customize_pages(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (page, name, tip) in [
                (Page::Keys, "Keys", "customize:Page Keys"),
                (Page::Ribbon, "Ribbon", "customize:Page Ribbon"),
            ] {
                let on = self.customize.page == page;
                let r = ui.selectable_label(on, name);
                r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, name));
                if crate::tips::on(r, tip, name, None).clicked() && !on {
                    self.customize.page = page;
                    self.customize.note.clear();
                    self.capturing = None;
                }
            }
        });
        ui.add_space(space::SM);
    }

    fn find_box(ui: &mut egui::Ui, text: &mut String) {
        ui.horizontal(|ui| {
            ui.label("Find a command");
            let r = ui.add(egui::TextEdit::singleline(text).desired_width(200.0));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Find a command"));
            crate::tips::on(r, "customize:Find", "Find a command", None);
        });
    }

    fn customize_keys(&mut self, ui: &mut egui::Ui) {
        let all = ui.button("Reset all keys");
        all.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Reset all keys"));
        if crate::tips::on(all, "settings:Reset keys", "Reset all keys", None).clicked() {
            self.keys.reset_all();
            self.key_note = "All the keys are as they were".into();
        }
        if !self.key_note.is_empty() {
            ui.label(RichText::new(self.key_note.as_str()).weak());
        }
        ui.add_space(space::SM);
        egui::Grid::new("customize-keys")
            .num_columns(3)
            .show(ui, |ui| {
                for (action, label) in ACTIONS {
                    self.key_row(ui, action, label);
                }
            });
        ui.add_space(space::MD);
        ui.label(RichText::new("Other commands").strong());
        ui.label(
            RichText::new("Type a name to give any command of the ribbon a key.")
                .weak()
                .size(crate::theme::text::SMALL),
        );
        Self::find_box(ui, &mut self.customize.find_keys);
        let find = self.customize.find_keys.clone();
        let own: Vec<&'static str> = self
            .keys
            .own_commands()
            .into_iter()
            .map(|(a, _)| a)
            .collect();
        let mut rows: Vec<&'static str> = own.clone();
        if !find.trim().is_empty() {
            rows.extend(
                ribboncustom::commands()
                    .iter()
                    .map(|c| c.label)
                    .filter(|l| {
                        matches(l, &find)
                            && !own.contains(l)
                            && !ACTIONS.iter().any(|(a, _)| a == l)
                    })
                    .take(MAX_ROWS),
            );
        }
        rows.retain(|l| matches(l, &find));
        egui::Grid::new("customize-keys-more")
            .num_columns(3)
            .show(ui, |ui| {
                for l in rows {
                    self.key_row(ui, l, l);
                }
            });
    }

    fn customize_ribbon(&mut self, ui: &mut egui::Ui) {
        // the Quick access group, in the order it is drawn
        ui.label(RichText::new(ribboncustom::QUICK_GROUP).strong());
        if self.ribbon_custom.quick().is_empty() {
            ui.label(
                RichText::new(
                    "Empty. Use \"Add\" on a command below to put it at the left of every tab.",
                )
                .weak()
                .size(crate::theme::text::SMALL),
            );
        }
        let quick: Vec<String> = self.ribbon_custom.quick().to_vec();
        egui::Grid::new("customize-quick")
            .num_columns(4)
            .show(ui, |ui| {
                for q in &quick {
                    ui.label(q);
                    for (text, by, tip) in [
                        ("Earlier", -1, "customize:Quick earlier"),
                        ("Later", 1, "customize:Quick later"),
                    ] {
                        let b = ui.button(text);
                        let name = format!("Move {q} {}", text.to_lowercase());
                        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
                        if crate::tips::on(b, tip, text, None).clicked() {
                            self.ribbon_custom.move_quick(q, by);
                        }
                    }
                    let b = ui.button("Remove");
                    let name = format!("Remove {q} from Quick access");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
                    if crate::tips::on(b, "customize:Quick remove", "Remove", None).clicked() {
                        self.ribbon_custom.remove_quick(q);
                        self.customize.note = format!("{q} left Quick access");
                    }
                    ui.end_row();
                }
            });
        ui.add_space(space::MD);
        let default = self.ribbon_custom.is_default();
        let r = ui.add_enabled(!default, egui::Button::new("Restore the ribbon"));
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !default, "Restore the ribbon"));
        let why = default.then_some("The ribbon is as it came.");
        if crate::tips::on(r, "customize:Restore", "Restore the ribbon", why).clicked() {
            self.ribbon_custom.reset();
            self.customize.note = "The ribbon is as it came".into();
        }
        if !self.customize.note.is_empty() {
            ui.label(RichText::new(self.customize.note.as_str()).weak());
        }
        ui.add_space(space::MD);
        ui.label(RichText::new("Commands").strong());
        // the tab to list
        let mut tabs: Vec<&'static str> = Vec::new();
        for c in ribboncustom::commands() {
            if !tabs.contains(&c.tab) {
                tabs.push(c.tab);
            }
        }
        self.customize.tab = self.customize.tab.min(tabs.len());
        ui.horizontal(|ui| {
            ui.label("Tab");
            let now = if self.customize.tab == 0 {
                "All"
            } else {
                tabs[self.customize.tab - 1]
            };
            let combo = egui::ComboBox::from_id_salt("customize-tab")
                .selected_text(now)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.customize.tab, 0, "All");
                    for (i, t) in tabs.iter().enumerate() {
                        ui.selectable_value(&mut self.customize.tab, i + 1, *t);
                    }
                });
            combo
                .response
                .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Customize tab"));
            crate::tips::on(combo.response, "customize:Tab", "Tab", None);
        });
        Self::find_box(ui, &mut self.customize.find_ribbon);
        let find = self.customize.find_ribbon.clone();
        let tab = (self.customize.tab > 0).then(|| tabs[self.customize.tab - 1]);
        let list: Vec<&ribboncustom::Command> = ribboncustom::commands()
            .iter()
            .filter(|c| tab.is_none_or(|t| c.tab == t) && matches(c.label, &find))
            .collect();
        if list.len() > MAX_ROWS {
            ui.label(
                RichText::new(format!(
                    "{} commands match: pick a tab or type part of a name.",
                    list.len()
                ))
                .weak()
                .size(crate::theme::text::SMALL),
            );
        }
        egui::Grid::new("customize-commands")
            .num_columns(3)
            .show(ui, |ui| {
                for c in list.into_iter().take(MAX_ROWS) {
                    self.command_row(ui, c);
                }
            });
    }

    /// One command: shown or hidden in its tab, and in or out of Quick access.
    fn command_row(&mut self, ui: &mut egui::Ui, c: &ribboncustom::Command) {
        let label = c.label;
        let protected = PROTECTED.contains(&label);
        let mut shown = !self.ribbon_custom.is_hidden(label);
        let before = shown;
        let name = label.to_owned();
        let r = ui
            .add_enabled_ui(!protected, |ui| {
                crate::theme::paint::checkbox(ui, &mut shown, label)
            })
            .inner;
        ui.label(
            RichText::new(format!("{} > {}", c.tab, c.group))
                .weak()
                .size(crate::theme::text::SMALL),
        );
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, !protected, shown, &name));
        let why = protected.then_some("This one stays, so you can always find your way back.");
        crate::tips::on(r, "customize:Show", "Show in the ribbon", why);
        if shown != before {
            if shown {
                self.ribbon_custom.show(label);
            } else if let Err(why) = self.ribbon_custom.hide(label) {
                self.customize.note = why.into();
            }
        }
        let in_quick = self.ribbon_custom.in_quick(label);
        let (text, tip, name) = if in_quick {
            (
                "In Quick access",
                "customize:Quick remove",
                format!("Remove {label} from Quick access"),
            )
        } else {
            (
                "Add",
                "customize:Quick add",
                format!("Add {label} to Quick access"),
            )
        };
        let b = ui.button(text);
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
        if crate::tips::on(b, tip, text, None).clicked() {
            if in_quick {
                self.ribbon_custom.remove_quick(label);
            } else if let Err(why) = self.ribbon_custom.add_quick(label) {
                self.customize.note = why.into();
            } else {
                self.customize.note = format!("{label} is in Quick access");
            }
        }
        ui.end_row();
    }
}

#[allow(dead_code)]
const _: usize = MAX_QUICK;

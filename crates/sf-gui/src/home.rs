//! The start screen (the Home tab): a narrow panel on the left with the program's name, its
//! version, the project and four buttons, and on the right the kinds of document to start, as four
//! tiles, with the files used last under them. Everything is sized in points, so it grows with the
//! interface size; the two parts scroll when the window is too small for them.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, FontId, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, WidgetInfo, WidgetType,
    pos2, vec2,
};
use sf_core::model::DocKind;

use crate::files::Purpose;
use crate::icons::{Place, size, state_of};
use crate::shell::Shell;
use crate::theme::{radius, space, text};

/// What the status line says while the start screen is shown.
pub const HOME_HINT: &str = "Start a new part, or open one you saved earlier.";

/// What the list of recent files says while it is empty.
pub const NOTHING_YET: &str = "Nothing opened yet. Start a new part, or open an existing one.";

/// The short quick start the Home page shows (the full guide is `docs/QUICKSTART.md` in the
/// source tree): (heading, text).
pub const QUICK_START: [(&str, &str); 6] = [
    (
        "1. Start a part",
        "Press New Part. The 3D Model tab of the ribbon has the tools to make a body.",
    ),
    (
        "2. Sketch",
        "Press Start 2D Sketch, pick a plane, draw a shape, then finish the sketch.",
    ),
    (
        "3. Make it solid",
        "Press Extrude and pull the sketch out into a body. Fillet, Hole and Shell change it further.",
    ),
    (
        "4. Save",
        "Press Ctrl+S. A part is a .sforge file; keep it in your project folder.",
    ),
    (
        "5. Print",
        "In the Print tab the toolbar over the 3D view has Move (M), Rotate (R), Support paint (L) and more. Export 3MF writes the file for your slicer.",
    ),
    (
        "6. Help is near",
        "Hold the pointer over any button for a tip, and press the mouse wheel on it for the long one. F1 lists every keyboard shortcut.",
    ),
];

/// The line about the tooltips, under the buttons of the Home page. It names the wheel as the
/// tooltips' own reminder does (`tips::HINT`, the words Tux asked for; run 3 found Home saying
/// "middle mouse button" beside it).
pub const TIP_LINE: &str =
    "Hold the pointer over a button for a tip. Press the mouse wheel on it for more.";

/// How low the left panel of the start screen may be before its gaps close up (points).
const COMPACT_LEFT: f32 = 320.0;

/// Where the open state of the Quick start window is kept (in the context's memory).
const QUICK_ID: &str = "home-quick-start-open";

/// Open or close the Quick start window (the link on Home).
pub fn toggle_quick_start(ctx: &egui::Context) {
    let id = egui::Id::new(QUICK_ID);
    let now = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ctx.data_mut(|d| d.insert_temp(id, !now));
}

/// The width of the panel on the left, in points.
pub const LEFT_WIDTH: f32 = 180.0;

/// The room kept at each side of the main part, in points.
pub const MAIN_MARGIN: f32 = 28.0;

/// The widest the column of the main part (the tiles, the recent files) is, in points: four
/// tiles at their widest and the gaps between them. A wider window puts it in the middle.
pub const MAIN_MAX: f32 = 4.0 * TILE_MAX + 3.0 * TILE_GAP;

/// The widest and narrowest a tile is, and the gap between two.
const TILE_MAX: f32 = 220.0;
const TILE_MIN: f32 = 110.0;
const TILE_GAP: f32 = 12.0;

/// The floating layout's hero band needs this much height (points) under the top bar; in less,
/// Home is laid out with the left panel, as in the classic layout.
pub const HERO_LEAST: f32 = 460.0;

/// The note under the New heading.
pub const ENDING_NOTE: &str = "Parts, assemblies, CAM sheets and drawings are all .sforge files.";

/// The column of the main part in `room` points across: the room left of it and its width.
pub fn column(room: f32) -> (f32, f32) {
    let w = room.clamp(0.0, MAIN_MAX);
    (((room - w) / 2.0).floor(), w)
}

/// The kinds of document the tiles start: (name, icon, what it is, the kind).
pub const TILES: [(&str, &str, &str, DocKind); 4] = [
    ("Part", "box", "A single solid body", DocKind::Part),
    (
        "Assembly",
        "assembly",
        "Parts placed together",
        DocKind::Assembly,
    ),
    (
        "CAM Sheet",
        "nest",
        "Flat parts nested to cut",
        DocKind::Cam,
    ),
    ("Drawing", "drawing", "Sheets of views", DocKind::Drawing),
];

/// The file ending every document has.
const ENDING: &str = ".sforge";

/// How much is kept of the list of recent files.
pub const RECENT_MAX: usize = 10;

/// Whether a ribbon button can be used while the start screen is in front: only those that need
/// no document (making or opening one, the window's own settings, undo of the session).
pub fn works_on_home(label: &str) -> bool {
    matches!(
        label,
        "New"
            | "Open"
            | "New Drawing"
            | "Undo"
            | "Redo"
            | "Settings"
            | "About"
            | "Keyboard shortcuts"
            | "Exit"
            | "Edition"
            | "Dark theme"
            | "Light theme"
            | "Bigger"
            | "Smaller"
            | "Reset size"
            | "SpaceMouse"
            | "Record Macro"
            | "Stop Recording"
            | "Play Macro"
            | "Macros"
    )
}

/// Whether a ribbon group is shown while the start screen is in front: it has a button that
/// works there ([`works_on_home`]). The others are left out of the ribbon on Home, with one line
/// in their place ([`ribbon_note`]).
pub fn group_works_on_home(g: &crate::ribbon::Group) -> bool {
    g.items.iter().any(|i| works_on_home(i.label))
}

/// The line the ribbon shows on Home in place of the groups that need a document: `some_kept`
/// when other groups of the tab are shown beside it.
pub fn ribbon_note(tab: &str, some_kept: bool) -> String {
    if some_kept {
        "The other tools of this tab work in a document: start one or open one below.".to_owned()
    } else {
        format!("The {tab} tools work in a document: start one or open one below.")
    }
}

/// The recent files that are still there, in the order they are kept.
pub fn recent_shown(recent: &[String]) -> Vec<String> {
    recent
        .iter()
        .filter(|p| Path::new(p).is_file())
        .take(RECENT_MAX)
        .cloned()
        .collect()
}

/// The name of a project folder as the panel shows it.
pub fn project_name(dir: Option<&Path>) -> String {
    dir.and_then(|d| d.file_name()).map_or_else(
        || "Default".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

impl Shell {
    /// The whole start screen, with the document tabs under it.
    pub fn home_ui(&mut self, ui: &mut egui::Ui) {
        self.home_status(ui.ctx());
        let tabs_h = size::TAB_STRIP + 12.0;
        let full = ui.available_rect_before_wrap();
        // an agent that can connect keeps its panel, so that what it asks is seen
        let agent = self.live.as_ref().is_some_and(|l| l.server.is_some());
        let agent_w = if agent {
            (full.width() * 0.24).clamp(200.0, 360.0)
        } else {
            0.0
        };
        // the floating layout: a hero band across the top in place of the left panel
        // (`topbar`), its content over the column of the main part
        // (a short window has no room for the band: with it, only the wordmark and one row of
        // buttons fitted at 1280 x 720 and 150 %; the left panel is shown there instead)
        let hero = if self.layout == crate::theme::Layout::Floating && full.height() >= HERO_LEAST {
            let room = (full.width() - agent_w - 2.0 * MAIN_MARGIN).max(0.0);
            let (pad, w) = column(room);
            let x0 = full.min.x + MAIN_MARGIN + pad;
            self.home_hero(ui, full, egui::Rangef::new(x0, x0 + w))
        } else {
            0.0
        };
        let full = Rect::from_min_max(pos2(full.min.x, full.min.y + hero), full.max);
        let body = Rect::from_min_max(
            full.min,
            pos2(full.max.x, (full.max.y - tabs_h).max(full.min.y + 40.0)),
        );
        let left_w = if hero > 0.0 {
            0.0
        } else {
            LEFT_WIDTH.min(body.width() * 0.4)
        };
        let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
        let main = Rect::from_min_max(
            pos2(left.max.x, body.min.y),
            pos2((body.max.x - agent_w).max(left.max.x + 40.0), body.max.y),
        );
        let v = ui.visuals().clone();
        let painter = ui.painter_at(body);
        painter.rect_filled(main, 0.0, v.extreme_bg_color);
        if left_w > 0.0 {
            painter.rect_filled(left, 0.0, v.panel_fill);
            painter.vline(
                left.max.x,
                left.y_range(),
                v.widgets.noninteractive.bg_stroke,
            );
            ui.scope_builder(
                UiBuilder::new().max_rect(left.shrink2(vec2(16.0, 0.0))),
                |ui| {
                    // (its scroll bar in sight when it does not fit: run 6, at 1000x720 and
                    // 150 % the last button was cut at the bottom with no sign of more)
                    ui.spacing_mut().scroll = crate::dialogshell::scroll_style();
                    let room = left.height();
                    egui::ScrollArea::vertical()
                        .id_salt("home-left")
                        .auto_shrink(false)
                        .show(ui, |ui| self.home_left(ui, room));
                },
            );
        }
        ui.scope_builder(
            UiBuilder::new().max_rect(main.shrink2(vec2(MAIN_MARGIN, 0.0))),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("home-main")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        // one column, as wide as four tiles at most, in the middle of the room
                        let (pad, w) = column(ui.available_width());
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                            ui.add_space(pad);
                            ui.vertical(|ui| {
                                ui.set_width(w);
                                self.home_main(ui, main.height(), hero > 0.0);
                            });
                        });
                    });
            },
        );
        if agent {
            let r = Rect::from_min_max(pos2(main.max.x, body.min.y), body.max);
            painter.vline(r.min.x, r.y_range(), v.widgets.noninteractive.bg_stroke);
            ui.scope_builder(UiBuilder::new().max_rect(r.shrink(8.0)), |ui| {
                self.agent_ui(ui)
            });
        }
        ui.advance_cursor_after_rect(body);
        self.home_quick_start(&ui.ctx().clone());
        self.example_dialog(&ui.ctx().clone());
        self.document_tabs_ui(ui);
    }

    /// The status line says what can be done here when the screen comes up, and while nothing
    /// else has been said.
    fn home_status(&mut self, ctx: &egui::Context) {
        let id = egui::Id::new("home-shown-pass");
        let now = ctx.cumulative_pass_nr();
        let last: Option<u64> = ctx.data(|d| d.get_temp(id));
        if last.is_none_or(|l| l + 1 < now) || self.status == "Ready" {
            self.status = HOME_HINT.to_owned();
        }
        ctx.data_mut(|d| d.insert_temp(id, now));
    }

    /// The folder the session keeps its files in, asked for once.
    pub(crate) fn home_project(&self, ctx: &egui::Context) -> Option<PathBuf> {
        let id = egui::Id::new("home-project");
        if let Some(p) = ctx.data(|d| d.get_temp::<Option<PathBuf>>(id)) {
            return p;
        }
        let p = self
            .live
            .as_ref()
            .and_then(|l| l.host.run(|s, _| s.project_dir.clone()))
            .flatten();
        ctx.data_mut(|d| d.insert_temp(id, p.clone()));
        p
    }

    /// The panel on the left: who, which project, and the four ways to begin. In a low panel
    /// (`room`, points) the gaps are closer, so the four buttons are whole in sight.
    fn home_left(&mut self, ui: &mut egui::Ui, room: f32) {
        let can = self.live.is_some();
        let why =
            (!can).then_some("There is no session here: these documents are only to look at.");
        let compact = room < COMPACT_LEFT;
        let gap = |wide: f32| if compact { (wide / 3.0).round() } else { wide };
        ui.add_space(gap(20.0));
        // the wordmark, as wide as the panel lets it be (its name, for a screen reader, is the product's)
        let width = ui.available_width().min(168.0);
        crate::brand::wordmark(ui, width, sf_core::APP_NAME);
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!("Version {}", sf_core::DISPLAY_VERSION))
                .size(size::GROUP)
                .weak(),
        );
        ui.add_space(4.0);
        let project = self.home_project(ui.ctx());
        let name = project_name(project.as_deref());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Project").size(size::GROUP).weak());
            let link = ui.add(
                egui::Button::new(RichText::new(&name).size(size::GROUP).underline()).frame(false),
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
                self.ask_file(Purpose::Open);
            }
        });
        ui.add_space(gap(22.0));
        let w = ui.available_width();
        let h = size::SMALL_BUTTON_HEIGHT + 6.0;
        for (label, primary) in [
            ("Open...", false),
            ("New Part", true),
            ("New Assembly", false),
            ("New CAM Sheet", false),
        ] {
            let text = RichText::new(label).size(size::CAPTION);
            let b = if primary {
                let k = crate::theme::tokens_of(ui);
                let (fill, ink) = (k.accent, k.text_on_accent);
                egui::Button::new(text.color(ink)).fill(fill)
            } else {
                egui::Button::new(text)
            };
            // the name in the middle of the button, as on the tiles
            let r = ui
                .add_enabled_ui(can, |ui| ui.add_sized(vec2(w, h), b))
                .inner;
            if crate::tips::on(r, &format!("home:{label}"), label, why).clicked() {
                match label {
                    "Open..." => self.ask_file(Purpose::Open),
                    "New Part" => self.new_document(DocKind::Part),
                    "New Assembly" => self.new_document(DocKind::Assembly),
                    _ => self.new_document(DocKind::Cam),
                }
            }
            ui.add_space(if compact { 4.0 } else { 6.0 });
        }
        ui.add_space(4.0);
        let link = ui.add(
            egui::Button::new(RichText::new("Quick start").size(size::CAPTION).underline())
                .frame(false),
        );
        link.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Quick start"));
        if crate::tips::on(link, "home:Quick start", "Quick start", None).clicked() {
            let id = egui::Id::new(QUICK_ID);
            let now = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            ui.ctx().data_mut(|d| d.insert_temp(id, !now));
        }
        // (the note about the file ending is under the New heading, in both layouts)
        let notes = |ui: &mut egui::Ui| {
            let t = crate::theme::tokens_of(ui);
            ui.label(
                RichText::new(TIP_LINE)
                    .size(crate::theme::text::CAPTION)
                    .color(t.text_muted),
            );
        };
        if ui.available_height() > 120.0 {
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.add_space(14.0);
                notes(ui);
            });
        } else {
            ui.add_space(14.0);
            notes(ui);
        }
    }

    /// The Quick start window, opened by the link on the left.
    fn home_quick_start(&mut self, ctx: &egui::Context) {
        let id = egui::Id::new(QUICK_ID);
        if !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
            return;
        }
        let mut open = true;
        egui::Window::new("Quick start")
            .open(&mut open)
            .collapsible(false)
            .default_width(380.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(100.0, 0.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for (head, text) in QUICK_START {
                            ui.label(RichText::new(head).strong());
                            ui.add(egui::Label::new(text).wrap());
                            ui.add_space(6.0);
                        }
                        ui.label(
                            RichText::new(
                                "The full guide is docs/QUICKSTART.md in the source tree.",
                            )
                            .weak()
                            .small(),
                        );
                    });
            });
        if !open {
            ctx.data_mut(|d| d.insert_temp(id, false));
        }
    }

    /// The right side: the tiles to start a document with, and the files used last. `floating`:
    /// the tip line is at the foot here (the classic layout has it in the left panel).
    fn home_main(&mut self, ui: &mut egui::Ui, height: f32, floating: bool) {
        let can = self.live.is_some();
        let why =
            (!can).then_some("There is no session here: these documents are only to look at.");
        let t = crate::theme::tokens_of(ui);
        // the free height goes to the gaps, as on a big screen; a small one keeps them small
        let gap = |part: f32, most: f32| (height * part).clamp(space::LG, most);
        ui.add_space(gap(0.08, 72.0));
        heading(ui, "New");
        ui.add_space(space::XS);
        ui.label(
            RichText::new(ENDING_NOTE)
                .size(text::SMALL)
                .color(t.text_muted),
        );
        ui.add_space(space::LG);
        let tile_w = ((ui.available_width() - 3.0 * TILE_GAP) / 4.0).clamp(TILE_MIN, TILE_MAX);
        // tall enough for the longest description: in a narrow window (1280 x 720 at 150 %) it
        // takes three lines
        let need = TILES
            .iter()
            .map(|(_, _, what, _)| {
                ui.painter()
                    .layout(
                        (*what).to_owned(),
                        FontId::proportional(text::SMALL),
                        t.text_muted,
                        tile_text_width(tile_w),
                    )
                    .size()
                    .y
            })
            .fold(0.0_f32, f32::max);
        let tile_h = tile_height(tile_w, need);
        let mut make = None;
        // (two rows of two when four do not fit beside each other: at 200 % in 1280 x 720 the
        // row ran on under the agent panel)
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(TILE_GAP, TILE_GAP);
            for (name, icon, what, kind) in TILES {
                let r = self.home_tile(ui, vec2(tile_w, tile_h), name, icon, what, can);
                let key = format!("home:{name}");
                if crate::tips::on(r, &key, name, why).clicked() && can {
                    make = Some(kind);
                }
            }
        });
        if let Some(kind) = make {
            self.new_document(kind);
        }
        ui.add_space(gap(0.07, 56.0));
        heading(ui, "Recent");
        ui.add_space(space::MD);
        let shown = recent_shown(&self.recent);
        let mut open = None;
        let w = ui.available_width();
        let row_h = (text::BODY + 16.0).ceil();
        let card = egui::Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(crate::theme::stroke::HAIRLINE, t.border))
            .corner_radius(radius::LG)
            .inner_margin(egui::Margin::same(space::XS as i8));
        card.show(ui, |ui| {
            ui.set_width(w - 2.0 * space::XS - 2.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            if shown.is_empty() {
                ui.add_space(space::LG);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(space::LG);
                    ui.label(
                        RichText::new(NOTHING_YET)
                            .size(text::BODY)
                            .color(t.text_muted),
                    );
                });
                ui.add_space(space::LG);
            }
            let rows = shown.len();
            for (i, p) in shown.into_iter().enumerate() {
                let path = Path::new(&p);
                let name = path
                    .file_name()
                    .map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
                let folder = path
                    .parent()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default();
                let sense = if can { Sense::click() } else { Sense::hover() };
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), sense);
                // a file that is open now says where it is in its life
                let tag = self
                    .docs
                    .iter()
                    .find(|d| d.path.as_deref() == Some(p.as_str()))
                    .map(|d| d.life_tag())
                    .unwrap_or_default();
                r.widget_info(|| {
                    let said = if tag.is_empty() {
                        String::new()
                    } else {
                        format!(" ({tag})")
                    };
                    WidgetInfo::labeled(WidgetType::Button, can, format!("Open {name}{said}"))
                });
                let painter = ui.painter();
                if r.hovered() && can {
                    painter.rect_filled(rect, radius::MD, t.hover);
                    crate::theme::paint::accent_mark(painter, rect, &t);
                } else if i + 1 < rows {
                    painter.hline(
                        rect.x_range().shrink(space::LG),
                        rect.bottom() - 0.5,
                        Stroke::new(crate::theme::stroke::HAIRLINE, t.border),
                    );
                }
                let mut right = rect.right() - space::LG;
                if !tag.is_empty() {
                    let g = painter.text(
                        pos2(right, rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        &tag,
                        FontId::proportional(text::SMALL),
                        t.warning,
                    );
                    right = g.left() - space::LG;
                }
                let named = painter.text(
                    pos2(rect.left() + space::LG, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(text::BODY),
                    t.text_strong,
                );
                let room = Rect::from_min_max(
                    pos2(named.right() + space::LG, rect.top()),
                    pos2(right.max(named.right() + space::LG), rect.bottom()),
                );
                // (on the name's baseline: the smaller text a little lower than centred)
                let base = rect.center().y + (text::BODY - text::SMALL) * 0.35;
                painter.with_clip_rect(room).text(
                    pos2(room.left(), base),
                    egui::Align2::LEFT_CENTER,
                    &folder,
                    FontId::proportional(text::SMALL),
                    t.text_muted,
                );
                if crate::tips::on(r, "home:Recent file", &p, why).clicked() && can {
                    open = Some(p.clone());
                }
            }
        });
        if let Some(p) = open {
            self.open_path(&p);
        }
        // Check for updates: only when the person presses its button
        ui.add_space(gap(0.05, 40.0));
        self.update_card(ui, "home");
        self.home_examples(ui);
        if floating {
            ui.add_space(space::XL);
            ui.label(
                RichText::new(TIP_LINE)
                    .size(text::CAPTION)
                    .color(t.text_muted),
            );
        }
        ui.add_space(space::LG);
    }

    /// One tile: a card with the icon on a soft accent chip, the name and what it makes, set
    /// from the left edge.
    fn home_tile(
        &mut self,
        ui: &mut egui::Ui,
        tile: egui::Vec2,
        name: &str,
        icon: &str,
        what: &str,
        can: bool,
    ) -> egui::Response {
        let sense = if can { Sense::click() } else { Sense::hover() };
        let (rect, r) = ui.allocate_exact_size(tile, sense);
        r.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                can,
                format!("{name}: {what} ({ENDING})"),
            )
        });
        let t = crate::theme::tokens_of(ui);
        let hot = r.hovered() && can;
        let (fill, border) = if hot {
            (t.hover, t.accent)
        } else {
            (t.surface, t.border)
        };
        ui.painter().rect(
            rect,
            radius::LG,
            fill,
            Stroke::new(crate::theme::stroke::HAIRLINE, border),
            StrokeKind::Inside,
        );
        let inner = rect.shrink(TILE_PAD);
        let wide = tile_wide(rect.width());
        let chip = Rect::from_min_size(inner.min, vec2(TILE_CHIP, TILE_CHIP));
        ui.painter().rect_filled(chip, radius::MD, t.accent_soft);
        let s = (TILE_CHIP - 2.0 * space::MD).min(size::BIG);
        self.icons.paint(
            ui,
            icon,
            Rect::from_center_size(chip.center(), vec2(s, s)),
            Place::Home,
            state_of(can, false, r.hovered()),
        );
        let p = ui.painter();
        // a wide tile has the name and the description beside the chip, a narrow one under it
        let text_at = if wide {
            pos2(chip.right() + TILE_NAME_GAP, inner.top())
        } else {
            pos2(inner.left(), chip.bottom() + TILE_NAME_GAP)
        };
        let named = p.text(
            text_at,
            egui::Align2::LEFT_TOP,
            name,
            FontId::proportional(text::TITLE),
            t.text_strong,
        );
        let what_box = Rect::from_min_max(pos2(text_at.x, named.bottom() + space::SM), inner.max);
        let galley = p.layout(
            what.to_owned(),
            FontId::proportional(text::SMALL),
            t.text_muted,
            what_box.width(),
        );
        p.with_clip_rect(what_box)
            .galley(what_box.min, galley, t.text_muted);
        r
    }
}

/// The room inside a tile, the side of its icon chip and the gap between the chip and the name.
const TILE_PAD: f32 = space::LG;
const TILE_CHIP: f32 = 40.0;
const TILE_NAME_GAP: f32 = 10.0;

/// From this width on a tile has its name and description beside the chip (a lower tile, so a
/// small window at a large interface size keeps the recent files in sight), below it under the
/// chip.
const TILE_WIDE: f32 = 160.0;

fn tile_wide(w: f32) -> bool {
    w >= TILE_WIDE
}

/// How wide the description of a tile `w` wide is laid out.
fn tile_text_width(w: f32) -> f32 {
    let inside = w - 2.0 * TILE_PAD;
    if tile_wide(w) {
        inside - TILE_CHIP - TILE_NAME_GAP
    } else {
        inside
    }
}

/// The height of a Home tile `w` wide whose description is `text` points high: the margin, the
/// chip, the name (a title line) and the description with the gaps between them.
fn tile_height(w: f32, text: f32) -> f32 {
    let name = crate::theme::text::TITLE * 1.4;
    let words = name + space::SM + text + 2.0;
    let inside = if tile_wide(w) {
        words.max(TILE_CHIP)
    } else {
        TILE_CHIP + TILE_NAME_GAP + words
    };
    (2.0 * TILE_PAD + inside).ceil()
}

/// A heading of the main part ("New", "Recent").
fn heading(ui: &mut egui::Ui, words: &str) {
    let t = crate::theme::tokens_of(ui);
    ui.label(
        RichText::new(words)
            .size(text::HEADING)
            .strong()
            .color(t.text_strong),
    );
}

/// The file named on the command line, if any: the first word that is no flag and no value of a
/// flag that takes one. The program opens it instead of the start screen.
pub fn file_argument(args: &[String]) -> Option<String> {
    const WITH_VALUE: [&str; 10] = [
        "--settings",
        "--scenario",
        "--level",
        "--run-dir",
        "--hook",
        "--ui-scale",
        "--tab",
        "--size",
        "--active",
        "--exit-after",
    ];
    let mut skip = false;
    for a in args.iter().skip(1) {
        if skip {
            skip = false;
        } else if WITH_VALUE.contains(&a.as_str()) {
            skip = true;
        } else if !a.starts_with("--") {
            return Some(a.clone());
        }
    }
    None
}

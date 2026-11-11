//! The start screen (the Home tab): a narrow panel on the left with the program's name, its
//! version, the project and four buttons, and on the right the kinds of document to start, as four
//! tiles, with the files used last under them. Everything is sized in points, so it grows with the
//! interface size; the two parts scroll when the window is too small for them.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, WidgetInfo,
    WidgetType, pos2, vec2,
};
use sf_core::model::DocKind;

use crate::files::Purpose;
use crate::icons::size;
use crate::shell::Shell;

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
        "Hold the pointer over any button for a tip, and press the middle mouse button on it for the long one. F1 lists every keyboard shortcut.",
    ),
];

/// The line about the tooltips, under the buttons of the Home page.
pub const TIP_LINE: &str =
    "Hold the pointer over a button for a tip. Press the middle mouse button on it for more.";

/// Where the open state of the Quick start window is kept (in the context's memory).
const QUICK_ID: &str = "home-quick-start-open";

/// The width of the panel on the left, in points.
pub const LEFT_WIDTH: f32 = 180.0;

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
        let body = Rect::from_min_max(
            full.min,
            pos2(full.max.x, (full.max.y - tabs_h).max(full.min.y + 40.0)),
        );
        // an agent that can connect keeps its panel, so that what it asks is seen
        let agent = self.live.as_ref().is_some_and(|l| l.server.is_some());
        let agent_w = if agent {
            (body.width() * 0.24).clamp(200.0, 360.0)
        } else {
            0.0
        };
        let left_w = LEFT_WIDTH.min(body.width() * 0.4);
        let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
        let main = Rect::from_min_max(
            pos2(left.max.x, body.min.y),
            pos2((body.max.x - agent_w).max(left.max.x + 40.0), body.max.y),
        );
        let v = ui.visuals().clone();
        let painter = ui.painter_at(body);
        painter.rect_filled(main, 0.0, v.extreme_bg_color);
        painter.rect_filled(left, 0.0, v.panel_fill);
        painter.vline(
            left.max.x,
            left.y_range(),
            v.widgets.noninteractive.bg_stroke,
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(left.shrink2(vec2(16.0, 0.0))),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("home-left")
                    .auto_shrink(false)
                    .show(ui, |ui| self.home_left(ui));
            },
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(main.shrink2(vec2(28.0, 0.0))),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("home-main")
                    .auto_shrink(false)
                    .show(ui, |ui| self.home_main(ui, main.height()));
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
    fn home_project(&self, ctx: &egui::Context) -> Option<PathBuf> {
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

    /// The panel on the left: who, which project, and the four ways to begin.
    fn home_left(&mut self, ui: &mut egui::Ui) {
        let can = self.live.is_some();
        let why =
            (!can).then_some("There is no session here: these documents are only to look at.");
        ui.add_space(20.0);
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
        ui.add_space(22.0);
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
                let (fill, ink) = if ui.visuals().dark_mode {
                    (
                        Color32::from_rgb(0x8e, 0x9f, 0xb3),
                        Color32::from_rgb(0x1a, 0x1d, 0x21),
                    )
                } else {
                    (
                        ui.visuals().selection.bg_fill,
                        ui.visuals().strong_text_color(),
                    )
                };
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
            ui.add_space(6.0);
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
        let note = "Parts, assemblies, CAM sheets and drawings are all .sforge files.";
        let notes = |ui: &mut egui::Ui| {
            ui.label(RichText::new(TIP_LINE).size(size::GROUP - 1.0).weak());
            ui.add_space(6.0);
            ui.label(RichText::new(note).size(size::GROUP - 1.0).weak());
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

    /// The right side: the tiles to start a document with, and the files used last.
    fn home_main(&mut self, ui: &mut egui::Ui, height: f32) {
        let can = self.live.is_some();
        let why =
            (!can).then_some("There is no session here: these documents are only to look at.");
        // the free height goes to the gaps, as on a big screen; a small one keeps them small
        let gap = |part: f32, most: f32| (height * part).clamp(10.0, most);
        ui.add_space(gap(0.10, 130.0));
        ui.label(RichText::new("New").size(size::TEXT + 2.0).strong());
        ui.add_space(gap(0.07, 100.0));
        let spacing = 12.0;
        let tile_w = ((ui.available_width() - 3.0 * spacing) / 4.0).clamp(92.0, 140.0);
        let tile_h = 108.0;
        let mut make = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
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
        ui.add_space(gap(0.10, 130.0));
        ui.label(RichText::new("Recent").size(size::TEXT + 2.0).strong());
        ui.add_space(8.0);
        let shown = recent_shown(&self.recent);
        if shown.is_empty() {
            ui.label(RichText::new(NOTHING_YET).size(size::CAPTION).weak());
        }
        let mut open = None;
        let row_h = size::CAPTION + 10.0;
        let w = ui.available_width().min(560.0);
        for p in shown {
            let path = Path::new(&p);
            let name = path
                .file_name()
                .map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
            let folder = path
                .parent()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            let sense = if can { Sense::click() } else { Sense::hover() };
            let (rect, r) = ui.allocate_exact_size(vec2(w, row_h), sense);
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
            if !tag.is_empty() {
                ui.painter().text(
                    pos2(rect.right() - 6.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    &tag,
                    FontId::proportional(size::CAPTION),
                    ui.visuals().warn_fg_color,
                );
            }
            if r.hovered() && can {
                ui.painter()
                    .rect_filled(rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            let font = FontId::proportional(size::CAPTION);
            let named = ui.painter().text(
                pos2(rect.left() + 6.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                &name,
                font.clone(),
                ui.visuals().text_color(),
            );
            ui.painter().with_clip_rect(rect).text(
                pos2(named.right() + 12.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                &folder,
                font,
                ui.visuals().weak_text_color(),
            );
            if crate::tips::on(r, "home:Recent file", &p, why).clicked() && can {
                open = Some(p.clone());
            }
        }
        if let Some(p) = open {
            self.open_path(&p);
        }
        // Check for updates: only when the person presses its button
        ui.add_space(gap(0.06, 60.0));
        self.update_card(ui, "home");
        ui.add_space(12.0);
    }

    /// One tile: a card with the icon, the name and what it makes, in three boxes.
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
        let v = ui.visuals();
        let border = if r.hovered() && can {
            v.selection.stroke
        } else {
            v.widgets.noninteractive.bg_stroke
        };
        let p = ui.painter();
        p.rect(rect, 3.0, v.panel_fill, border, StrokeKind::Inside);
        let inner = rect.shrink(6.0);
        let well = v.extreme_bg_color;
        let icon_box = Rect::from_min_size(inner.min, vec2(inner.width(), inner.height() * 0.38));
        let name_box = Rect::from_min_size(
            pos2(inner.min.x, icon_box.max.y + 4.0),
            vec2(inner.width(), inner.height() * 0.22),
        );
        let what_box = Rect::from_min_max(pos2(inner.min.x, name_box.max.y + 4.0), inner.max);
        for b in [icon_box, name_box, what_box] {
            p.rect(b, 2.0, well, Stroke::NONE, StrokeKind::Inside);
        }
        let s = size::BIG.min(icon_box.height() - 4.0);
        self.icons.paint(
            ui,
            icon,
            Rect::from_center_size(icon_box.center(), vec2(s, s)),
            !can,
        );
        let v = ui.visuals();
        let p = ui.painter();
        p.text(
            name_box.center(),
            egui::Align2::CENTER_CENTER,
            name,
            FontId::proportional(size::CAPTION + 1.0),
            v.strong_text_color(),
        );
        let mut job = egui::text::LayoutJob::simple(
            format!("{what}  {ENDING}"),
            FontId::proportional(size::GROUP - 1.0),
            v.weak_text_color(),
            what_box.width() - 6.0,
        );
        job.halign = egui::Align::Center;
        let galley = ui.painter().layout_job(job);
        let at = pos2(
            what_box.center().x,
            what_box.center().y - galley.size().y / 2.0,
        );
        p.with_clip_rect(what_box)
            .galley(at, galley, v.weak_text_color());
        r
    }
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

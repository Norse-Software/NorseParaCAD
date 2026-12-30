//! The examples on the start screen: a card with a picture and a line for each example that
//! travels with the program (`sf_io::examples`). A click opens a copy with no file yet; an
//! example of several files asks where to put the copy first. Nothing is shown when the files
//! are not there.

use std::path::PathBuf;

use eframe::egui::{
    self, FontId, Rect, RichText, Sense, Stroke, StrokeKind, WidgetInfo, WidgetType, pos2, vec2,
};
use serde_json::{Value, json};
use sf_io::examples::{EXAMPLES, Example, PICTURE, dir, is_there};

use crate::filebrowser::{FileBrowser, Memory, Mode, Outcome, View};
use crate::shell::Shell;
use crate::theme::{radius, space, text};

/// What the section is headed, and the line under the heading.
pub const HEADING: &str = "Examples";
pub const NOTE: &str = "A click opens a copy of your own. The examples themselves are not changed.";

/// The widest and narrowest a card is, and the gap between two.
const CARD_MAX: f32 = 176.0;
const CARD_MIN: f32 = 136.0;
const GAP: f32 = 12.0;
const PAD: f32 = 8.0;
/// The height of the picture as a part of its width.
const PICTURE_SHAPE: f32 = 0.7;

/// What the Home page keeps about the examples.
#[derive(Default)]
pub struct State {
    /// The examples folder, looked for once.
    found: Option<Option<PathBuf>>,
    pictures: std::collections::HashMap<&'static str, Option<egui::TextureHandle>>,
    /// The dialog that asks where the copy of an example of several files goes.
    pub asking: Option<(&'static str, FileBrowser)>,
}

/// The key of a card's tip (`tips_data.rs`).
pub fn tip_key(name: &str) -> String {
    format!("home:Example {name}")
}

/// What a screen reader (and a test) calls a card.
pub fn card_label(e: &Example) -> String {
    format!("Example {}: {}", e.title, e.line)
}

impl Shell {
    fn examples_dir(&mut self) -> Option<PathBuf> {
        self.examples.found.get_or_insert_with(dir).clone()
    }

    /// The cards, under a heading; nothing at all when the examples are not there.
    pub(crate) fn home_examples(&mut self, ui: &mut egui::Ui) {
        let Some(folder) = self.examples_dir() else {
            return;
        };
        let shown: Vec<&'static Example> =
            EXAMPLES.iter().filter(|e| is_there(&folder, e)).collect();
        if shown.is_empty() {
            return;
        }
        let can = self.live.is_some();
        let why = (!can).then_some("There is no session here: the examples cannot be opened.");
        let t = crate::theme::tokens_of(ui);
        ui.add_space(space::XL);
        ui.label(
            RichText::new(HEADING)
                .size(text::HEADING)
                .strong()
                .color(t.text_strong),
        );
        ui.add_space(space::XS);
        ui.label(RichText::new(NOTE).size(text::SMALL).color(t.text_muted));
        ui.add_space(space::LG);
        let n = EXAMPLES.len() as f32;
        let w = ((ui.available_width() - (n - 1.0) * GAP) / n)
            .floor()
            .clamp(CARD_MIN, CARD_MAX);
        // every card as high as the one with the most words
        let words = shown
            .iter()
            .map(|e| {
                let high = |s: &str, size: f32| {
                    ui.painter()
                        .layout(
                            s.to_owned(),
                            FontId::proportional(size),
                            t.text_muted,
                            w - 2.0 * PAD,
                        )
                        .size()
                        .y
                };
                high(e.title, text::BODY) + space::XS + high(e.line, text::SMALL)
            })
            .fold(0.0_f32, f32::max);
        let picture_h = ((w - 2.0 * PAD) * PICTURE_SHAPE).round();
        let h = (picture_h + words + 3.0 * PAD + 2.0).ceil();
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            for e in shown {
                let sense = if can { Sense::click() } else { Sense::hover() };
                let (rect, r) = ui.allocate_exact_size(vec2(w, h), sense);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, card_label(e)));
                let picture = self
                    .examples
                    .pictures
                    .entry(e.name)
                    .or_insert_with(|| {
                        let bytes = std::fs::read(folder.join(e.name).join(PICTURE)).ok()?;
                        let image = eframe::icon_data::from_png_bytes(&bytes).ok()?;
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [image.width as usize, image.height as usize],
                            &image.rgba,
                        );
                        Some(ui.ctx().load_texture(
                            format!("example-{}", e.name),
                            image,
                            egui::TextureOptions::LINEAR,
                        ))
                    })
                    .clone();
                let hot = r.hovered() && can;
                let (fill, border) = if hot {
                    (t.hover, t.accent)
                } else {
                    (t.surface, t.border)
                };
                let p = ui.painter();
                p.rect(
                    rect,
                    radius::LG,
                    fill,
                    Stroke::new(crate::theme::stroke::HAIRLINE, border),
                    StrokeKind::Inside,
                );
                let at = Rect::from_min_size(
                    rect.min + vec2(PAD, PAD),
                    vec2(rect.width() - 2.0 * PAD, picture_h),
                );
                if let Some(tex) = picture {
                    p.image(
                        tex.id(),
                        at,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                let inner = rect.shrink(PAD);
                let mut y = at.bottom() + PAD;
                for (words, size, colour) in [
                    (e.title, text::BODY, t.text_strong),
                    (e.line, text::SMALL, t.text_muted),
                ] {
                    let g = p.layout(
                        words.to_owned(),
                        FontId::proportional(size),
                        colour,
                        inner.width(),
                    );
                    let high = g.size().y;
                    p.galley(pos2(inner.left(), y), g, colour);
                    y += high + space::XS;
                }
                if crate::tips::on(r, &tip_key(e.name), e.title, why).clicked() && can {
                    clicked = Some(e);
                }
            }
        });
        if let Some(e) = clicked {
            self.open_example(e);
        }
    }

    /// Open a copy of an example, asking where first when it has several files.
    fn open_example(&mut self, e: &'static Example) {
        if e.parts.is_empty() {
            self.send("example.open", json!({"name": e.name}));
            self.status = format!("{}...", "Open");
            return;
        }
        let window = if self.screen.is_finite() && self.screen.width() > 40.0 {
            self.screen
        } else {
            Rect::from_min_size(egui::Pos2::ZERO, vec2(1400.0, 900.0))
        };
        let size = crate::dialogplace::file_dialog_size(window);
        let view = if self.file_memory.list {
            View::List
        } else {
            View::Grid
        };
        let browser = FileBrowser::new(
            Mode::Save,
            &format!("Save your copy of the {} example", e.title),
            "Norse ParaCAD documents",
            &["sforge"],
            self.last_folder.clone(),
            e.main,
            view,
        )
        .placed(
            crate::dialogplace::centred_in(window, size),
            size,
            vec2(520.0_f32.min(size.x), 380.0_f32.min(size.y)),
        );
        self.examples.asking = Some((e.name, browser));
        self.status = format!(
            "The {} example has {} files: choose where your copy goes",
            e.title,
            e.parts.len() + 1
        );
    }

    /// The dialog that asks where the copy goes, while it is open.
    pub(crate) fn example_dialog(&mut self, ctx: &egui::Context) {
        let Some((name, browser)) = self.examples.asking.as_mut() else {
            return;
        };
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            && !browser.escape()
        {
            self.examples.asking = None;
            return;
        }
        let outcome = browser.show(ctx);
        if outcome == Outcome::Open {
            return;
        }
        let name = *name;
        let replace = browser
            .replace_confirmed()
            .map(std::path::Path::to_path_buf);
        let memory = Memory {
            folder: Some(browser.dir().to_path_buf()),
            list: browser.view() == View::List,
        };
        self.examples.asking = None;
        if memory != self.file_memory {
            if let Some(s) = &self.settings_path {
                memory.save(&s.with_file_name(crate::filebrowser::MEMORY_FILE));
            }
            self.file_memory = memory;
        }
        if let Outcome::Chosen(path) = outcome {
            self.last_folder = path.parent().map(std::path::Path::to_path_buf);
            let overwrite = replace.as_ref() == Some(&path);
            self.send(
                "example.open",
                json!({"name": name, "path": path.display().to_string(), "overwrite": overwrite}),
            );
            self.status = format!("{}...", "Open");
        }
    }

    /// A copy that has a file goes to the list of recent files, like any file that was opened.
    pub(crate) fn example_answered(&mut self, name: &str, result: &Value) {
        if name == "example.open"
            && result["ok"] == json!(true)
            && let Some(p) = result["result"]["path"].as_str()
        {
            self.remember_file(p);
        }
    }
}

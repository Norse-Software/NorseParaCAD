//! A picture under the sketch: the Image window and the Image tool. The window takes the file
//! (typed, or chosen with Browse) and lists the pictures the sketch holds, each with its
//! opacity, a switch for showing it, a button to set its scale from a known distance, and a
//! button to remove it. The Image tool places a picture with two clicks (opposite corners of the
//! box it is fitted into), or, after Set scale, takes two places on the picture and the real
//! distance between them. The picture is drawn behind the grid and is never part of a profile.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use eframe::egui::{self, Color32, WidgetInfo, WidgetType};
use serde_json::json;

use crate::shell::Shell;
use crate::sketchedit::{SUnderlay, V2};
use crate::sketchui::SketchEdit;

/// What the window holds while it is open.
#[derive(Debug, Clone, Default)]
pub struct ImageDialog {
    pub open: bool,
    pub path: String,
    pub error: String,
    /// Clicks made so far, for a placing or a scale.
    pub picks: Vec<V2>,
    /// The picture whose scale is being set, with the distance typed.
    pub scaling: Option<u64>,
    pub distance: String,
}

/// The pixels of the pictures the window has asked for, by picture, with the fingerprint they
/// were read with.
#[derive(Default)]
pub struct Pictures {
    pub pixels: HashMap<u64, (u64, Arc<egui::ColorImage>)>,
    pub asked: HashSet<(u64, u64)>,
}

impl std::fmt::Debug for Pictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pictures({})", self.pixels.len())
    }
}

impl SketchEdit {
    /// A click of the Image tool at `at`. Returns what to say.
    pub fn image_click(&mut self, at: V2) -> Option<String> {
        if self.image.scaling.is_some() {
            if self.image.picks.len() >= 2 {
                self.image.picks.clear();
            }
            self.image.picks.push(at);
            return None;
        }
        if self.image.path.trim().is_empty() {
            self.image.open = true;
            return Some("Choose a picture file in the Image window first.".into());
        }
        self.image.picks.push(at);
        if let [a, b] = self.image.picks[..] {
            self.image.picks.clear();
            if (a[0] - b[0]).abs() < 1e-6 || (a[1] - b[1]).abs() < 1e-6 {
                return Some("Click two corners that are apart in both directions.".into());
            }
            self.send(
                "sketch.add_underlay",
                json!({"path": self.image.path.trim(), "corner": a, "corner2": b}),
            );
        }
        None
    }

    /// Ask for the pixels of every picture of the sketch that has not been read yet.
    pub fn images_wanted(&mut self) {
        let Some(v) = &self.view else { return };
        let missing: Vec<(u64, u64)> = v
            .underlays
            .iter()
            .filter(|u| {
                self.pictures
                    .pixels
                    .get(&u.id)
                    .is_none_or(|(rev, _)| *rev != u.rev)
                    && !self.pictures.asked.contains(&(u.id, u.rev))
            })
            .map(|u| (u.id, u.rev))
            .collect();
        for (id, rev) in missing {
            self.pictures.asked.insert((id, rev));
            self.send("sketch.underlay_data", json!({"underlay": id}));
        }
    }

    /// The pixels came back: decode them for drawing.
    pub fn image_arrived(&mut self, result: &serde_json::Value) -> Option<String> {
        use base64::Engine as _;
        let id = result["underlay"].as_u64()?;
        let rev = result["rev"].as_u64()?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(result["data_base64"].as_str()?)
            .ok()?;
        let decoded = sf_bridge::surfaces::decode_png(&bytes)
            .or_else(|| sf_bridge::surfaces::decode_jpeg(&bytes));
        let Some((w, h, rgba)) = decoded else {
            return Some("That picture could not be shown (it is kept in the sketch).".into());
        };
        let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        self.pictures.pixels.insert(id, (rev, Arc::new(image)));
        None
    }

    fn underlay(&self, id: u64) -> Option<&SUnderlay> {
        self.view.as_ref()?.underlays.iter().find(|u| u.id == id)
    }
}

/// Draw the pictures of the sketch, behind everything else.
pub fn paint_underlays(
    painter: &egui::Painter,
    ctx: &egui::Context,
    e: &SketchEdit,
    at: &dyn Fn(V2) -> egui::Pos2,
) {
    let Some(v) = &e.view else { return };
    for u in v.underlays.iter().filter(|u| u.visible) {
        let Some((rev, image)) = e.pictures.pixels.get(&u.id) else {
            continue;
        };
        let key = egui::Id::new(("sketch-picture", e.feature, u.id, *rev));
        let tex: egui::TextureHandle = match ctx.data_mut(|d| d.get_temp(key)) {
            Some(t) => t,
            None => {
                let t = ctx.load_texture(
                    format!("sketch-picture-{}", u.id),
                    (**image).clone(),
                    egui::TextureOptions::LINEAR,
                );
                ctx.data_mut(|d| d.insert_temp(key, t.clone()));
                t
            }
        };
        let rect = egui::Rect::from_two_pos(
            at(u.corner),
            at([u.corner[0] + u.width, u.corner[1] + u.height]),
        );
        let alpha = (u.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        painter.image(
            tex.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::from_white_alpha(alpha),
        );
    }
}

/// The id of the Image window.
pub const IMAGE_WINDOW: &str = "sketch-image-window";

/// The footer's hint of the Image window: Esc closes it once no picture is being placed.
pub const ESC_CLOSES: &str = "Esc closes";

impl Shell {
    pub fn sketch_image_window(&mut self, ctx: &egui::Context, e: &mut SketchEdit) {
        if !e.image.open {
            return;
        }
        let mut ask_file = false;
        let mut place = false;
        let mut sends: Vec<(&'static str, serde_json::Value)> = Vec::new();
        let mut scale_for: Option<u64> = None;
        let mut apply_scale = false;
        let mut cancel_scale = false;
        let pictures: Vec<SUnderlay> = e
            .view
            .as_ref()
            .map(|v| v.underlays.clone())
            .unwrap_or_default();
        let d = &mut e.image;
        let id = egui::Id::new(IMAGE_WINDOW);
        // (at the right of the view, as a tool's window: the canvas stays free for the clicks)
        let win = self.at_view_right(egui::Window::new("Image").resizable(false));
        let head = crate::dialogshell::Head::new("Image")
            .purpose(Some(
                "A picture to trace over. It is not part of the shape.",
            ))
            .closable();
        let shown = crate::dialogshell::show(ctx, id, win, &head, |ui| {
            ui.horizontal(|ui| {
                let t = crate::theme::paint::field(
                    ui,
                    egui::TextEdit::singleline(&mut d.path).desired_width(240.0),
                    "",
                );
                t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Picture file"));
                let b = ui.button("Browse...");
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Browse for picture")
                });
                if crate::tips::on(b, "dialog:Browse", "Browse...", None).clicked() {
                    ask_file = true;
                }
            });
            if !d.error.is_empty() {
                ui.colored_label(crate::theme::tokens_of(ui).danger, &d.error);
            }
            for u in &pictures {
                crate::dialogshell::section(
                    ui,
                    &format!("{} ({:.1} x {:.1} mm)", u.name, u.width, u.height),
                );
                ui.horizontal(|ui| {
                    let mut shown = u.visible;
                    let s = crate::theme::paint::checkbox(ui, &mut shown, "Shown");
                    s.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, shown, "Picture shown")
                    });
                    if s.changed() {
                        sends.push((
                            "sketch.set_underlay",
                            json!({"underlay": u.id, "visible": shown}),
                        ));
                    }
                    let mut o = u.opacity;
                    let slider = crate::theme::paint::slider(
                        ui,
                        egui::Slider::new(&mut o, 0.0..=1.0).text("Opacity"),
                    );
                    slider.widget_info(|| WidgetInfo::slider(true, o, "Picture opacity"));
                    if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                        sends.push((
                            "sketch.set_underlay",
                            json!({"underlay": u.id, "opacity": o}),
                        ));
                    }
                });
                ui.horizontal(|ui| {
                    let s = ui.button("Set scale");
                    s.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Picture set scale")
                    });
                    if crate::tips::on(s, "sketch:Image scale", "Set scale", None).clicked() {
                        scale_for = Some(u.id);
                    }
                    let r = ui.button("Remove");
                    r.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Picture remove")
                    });
                    if crate::tips::on(r, "sketch:Image remove", "Remove", None).clicked() {
                        sends.push(("sketch.remove_underlay", json!({"underlay": u.id})));
                    }
                });
                if d.scaling == Some(u.id) {
                    crate::theme::panel::note(
                        ui,
                        if d.picks.len() < 2 {
                            "Click two places on the picture whose distance you know."
                        } else {
                            "Type the real distance between the two places."
                        },
                    );
                    ui.horizontal(|ui| {
                        ui.label("Distance between them");
                        let unit = "mm";
                        let t = crate::theme::paint::field(
                            ui,
                            egui::TextEdit::singleline(&mut d.distance)
                                .desired_width(70.0 + crate::dialogshell::unit_room(ui, unit)),
                            unit,
                        );
                        t.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "Real distance")
                        });
                        let a = crate::dialogshell::secondary_button(
                            ui,
                            "Apply scale",
                            d.picks.len() == 2,
                        );
                        a.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                d.picks.len() == 2,
                                "Apply picture scale",
                            )
                        });
                        let why = (d.picks.len() < 2).then_some("Click two places first.");
                        if crate::tips::on(a, "sketch:Image scale", "Apply scale", why).clicked() {
                            apply_scale = true;
                        }
                        let c = crate::dialogshell::secondary_button(ui, "Cancel", true);
                        c.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, true, "Cancel picture scale")
                        });
                        if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                            cancel_scale = true;
                        }
                    });
                }
            }
            // the footer: the hint, and placing a picture as the one primary
            crate::dialogshell::footer(ui, Some(ESC_CLOSES), |ui| {
                let p = crate::dialogshell::primary_button(ui, "Place picture", true);
                if crate::tips::on(p, "sketch:Image", "Image", None).clicked() {
                    place = true;
                }
            });
        });
        let open = !shown.closed;
        let mut said = None;
        if place {
            if e.image.path.trim().is_empty() {
                e.image.error = "Choose a picture file first.".into();
            } else {
                e.image.error.clear();
                e.image.scaling = None;
                e.image.picks.clear();
                e.tool = crate::sketchedit::Tool::Image;
                said = Some("Image: click one corner of the picture".to_owned());
            }
        }
        if let Some(id) = scale_for {
            e.image.scaling = Some(id);
            e.image.picks.clear();
            e.image.distance.clear();
            e.tool = crate::sketchedit::Tool::Image;
        }
        if apply_scale && let Some(id) = e.image.scaling {
            match (
                e.image
                    .distance
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|d| *d > 0.0),
                e.image.picks.as_slice(),
            ) {
                (Some(dist), [a, b]) => {
                    sends.push((
                        "sketch.scale_underlay",
                        json!({"underlay": id, "from": a, "to": b, "distance": dist}),
                    ));
                    e.image.scaling = None;
                    e.image.picks.clear();
                }
                _ => e.image.error = "Type a distance above zero.".into(),
            }
        }
        if cancel_scale {
            e.image.scaling = None;
            e.image.picks.clear();
        }
        for (name, args) in sends {
            e.send(name, args);
        }
        if e.image.scaling.is_some_and(|id| e.underlay(id).is_none()) {
            e.image.scaling = None;
        }
        if !open {
            e.image.open = false;
            e.image.scaling = None;
            e.image.picks.clear();
        }
        if let Some(s) = said {
            self.status = s;
        }
        if ask_file {
            self.ask_file(crate::files::Purpose::SketchImage);
        }
    }
}

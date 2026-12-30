//! The Appearance window: how the surfaces of a part look. A library of appearances to click, the
//! textures kept in the part (and a way to bring an image in as one), the mapping of the texture,
//! opacity, gloss and an own colour, put on the whole part, the body or the face selected in the
//! 3D view. Everything is a session command (`part.set_surface`, `part.clear_surface`,
//! `part.import_texture`, read back with `part.surfaces` and `texture.list`), the same an agent
//! would give.

use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText, Sense, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_core::appearances::{PROJECTIONS, Surface};
use sf_viewport::Element;

use crate::shell::Shell;

/// What the window puts a look on, as the person chose it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Aim {
    #[default]
    Part,
    Body,
    Face,
}

/// Where a look goes, as the session is told it.
#[derive(Debug, Clone, PartialEq)]
pub enum Spot {
    /// Every body that has no look of its own (`body: "*"`).
    Part,
    Body(String),
    /// A face: a point on it to name it by, its number in the part and the body it is in.
    Face {
        near: [f64; 3],
        index: usize,
        body: String,
    },
}

impl Spot {
    /// The arguments that say where, for `part.set_surface` and `part.clear_surface`.
    pub fn args(&self, doc: &str) -> Value {
        match self {
            Spot::Part => json!({"doc": doc, "body": "*"}),
            Spot::Body(n) => json!({"doc": doc, "body": n}),
            Spot::Face { near, .. } => json!({"doc": doc, "face": {"near": near}}),
        }
    }

    /// A name for the place that stays the same while the place does.
    fn key(&self) -> String {
        match self {
            Spot::Part => "*".to_owned(),
            Spot::Body(n) => format!("body:{n}"),
            Spot::Face { index, .. } => format!("face:{index}"),
        }
    }
}

/// One appearance of the library, as `appearance.list` gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct LibItem {
    pub name: String,
    pub group: String,
    pub colour: [u8; 3],
    pub gloss: f64,
    pub metallic: f64,
    pub opacity: f64,
}

/// One texture kept in the part, as `texture.list` gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct TexRow {
    pub name: String,
    pub width: u64,
    pub height: u64,
    pub used_by: u64,
}

/// The library list of the Appearance window: at most this tall, and never less than this when
/// the view is short (then the window scrolls the list, not its buttons out of sight).
const LIBRARY_MAX: f32 = 190.0;
const LIBRARY_MIN: f32 = 72.0;

/// The state of the window.
pub struct SurfaceUi {
    pub doc: String,
    pub aim: Aim,
    pub groups: Vec<String>,
    pub library: Vec<LibItem>,
    pub textures: Vec<TexRow>,
    /// The last answer of `part.surfaces`.
    pub surfaces: Option<Value>,
    /// The look of the place as the window shows it, and as the session last had it. When they
    /// differ and nothing is on its way, the window sends the draft.
    pub draft: Surface,
    pub base: Surface,
    draft_key: String,
    /// Writes sent and not yet answered.
    pub writes: usize,
    reading: bool,
    reread: bool,
    synced: bool,
    seen: (u64, usize, usize),
    /// Tile size, offset x and offset y as typed.
    fields: [String; 3],
    pub note: String,
    pub note_is_error: bool,
    /// Where the window is on the screen.
    pub rect: Option<egui::Rect>,
    /// How tall the library list was drawn last time (the window less it is the rest of it).
    library_h: Option<f32>,
    /// How many `part.set_surface` were sent.
    pub sends: u64,
}

impl SurfaceUi {
    fn new(doc: String) -> SurfaceUi {
        SurfaceUi {
            doc,
            aim: Aim::Part,
            groups: Vec::new(),
            library: Vec::new(),
            textures: Vec::new(),
            surfaces: None,
            draft: Surface::default(),
            base: Surface::default(),
            draft_key: String::new(),
            writes: 0,
            reading: false,
            reread: true,
            synced: false,
            seen: (0, 0, 0),
            fields: [String::new(), String::new(), String::new()],
            note: String::new(),
            note_is_error: false,
            rect: None,
            library_h: None,
            sends: 0,
        }
    }

    /// The look assigned to the place now, and the look it is drawn with, from `part.surfaces`.
    pub fn now(&self, spot: &Spot) -> Option<(Value, Value)> {
        let s = self.surfaces.as_ref()?;
        let bodies = s["bodies"].as_array()?;
        let body = |name: &str| bodies.iter().find(|b| b["name"] == name);
        match spot {
            Spot::Part => {
                let b = bodies.first()?;
                Some((b["assigned"].clone(), b["effective"].clone()))
            }
            Spot::Body(n) => {
                let b = body(n)?;
                Some((b["assigned"].clone(), b["effective"].clone()))
            }
            Spot::Face { index, body: n, .. } => {
                let own = s["faces"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|f| f["index"].as_u64() == Some(*index as u64));
                match own {
                    Some(f) => Some((f["surface"].clone(), f["effective"].clone())),
                    None => body(n).map(|b| (Value::Null, b["effective"].clone())),
                }
            }
        }
    }

    fn load(&mut self, spot: &Spot) {
        let assigned = self.now(spot).map(|(a, _)| a).unwrap_or(Value::Null);
        let s: Surface = if assigned.is_object() {
            serde_json::from_value(assigned).unwrap_or_default()
        } else {
            Surface::default()
        };
        self.fields = [num(s.scale_mm), num(s.offset_mm[0]), num(s.offset_mm[1])];
        self.draft = s.clone();
        self.base = s;
    }
}

fn num(v: f64) -> String {
    let t = format!("{v:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn parse(t: &str) -> Option<f64> {
    t.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

fn hex(hex: &str) -> Option<[u8; 3]> {
    let t = sf_core::materials::plain_colour(hex)?;
    let v = u32::from_str_radix(&t[1..], 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// What a look comes to in words: `Brass`, `#336699`, with the texture, and where it came from.
pub fn summary(effective: &Value) -> String {
    let mut what = match (
        effective["appearance"].as_str(),
        effective["colour"].as_array(),
    ) {
        (Some(a), _) => a.to_owned(),
        (None, Some(c)) if c.len() == 3 => format!(
            "#{:02x}{:02x}{:02x}",
            c[0].as_u64().unwrap_or(0),
            c[1].as_u64().unwrap_or(0),
            c[2].as_u64().unwrap_or(0)
        ),
        _ => "the plain colour".to_owned(),
    };
    if let Some(t) = effective["texture"].as_str() {
        what = format!("{what} with the texture {t}");
    }
    let from = match effective["source"].as_str() {
        Some("face") => "the face",
        Some("body") => "the body",
        Some("part") => "the part's own colour",
        _ => "nothing chosen",
    };
    format!("{what} (from {from})")
}

/// The small words under a swatch: gloss, metal and how see-through.
pub fn finish_words(item: &LibItem) -> String {
    let mut w = format!("gloss {:.0}%", item.gloss * 100.0);
    if item.metallic >= 0.5 {
        w.push_str(", metal");
    }
    if item.opacity < 1.0 {
        w.push_str(&format!(", {:.0}% opaque", item.opacity * 100.0));
    }
    w
}

/// A swatch with the appearance's name and finish, to click.
fn swatch_row(ui: &mut egui::Ui, item: &LibItem, chosen: bool) -> egui::Response {
    let w = ui.available_width().max(200.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 22.0), Sense::click());
    resp.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Button,
            true,
            chosen,
            format!("{} appearance", item.name),
        )
    });
    if ui.is_rect_visible(rect) {
        let vis = ui.style().interact_selectable(&resp, chosen);
        let painter = ui.painter();
        if chosen || resp.hovered() {
            painter.rect_filled(rect, 3.0, vis.weak_bg_fill);
        }
        let sw = egui::Rect::from_min_size(rect.min + egui::vec2(3.0, 3.0), egui::vec2(16.0, 16.0));
        let [r, g, b] = item.colour;
        painter.rect_filled(sw, 3.0, Color32::from_rgb(r, g, b));
        painter.rect_stroke(
            sw,
            3.0,
            egui::Stroke::new(1.0, crate::theme::tokens_of(ui).border_strong),
            egui::StrokeKind::Inside,
        );
        painter.text(
            egui::pos2(sw.right() + 6.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &item.name,
            egui::TextStyle::Body.resolve(ui.style()),
            vis.text_color(),
        );
        painter.text(
            egui::pos2(rect.right() - 4.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            finish_words(item),
            egui::TextStyle::Small.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    }
    resp
}

/// What a click in the window asks for that is done once the window is drawn.
enum Ask {
    Clear,
    Import,
}

impl Shell {
    /// The place the window puts a look on now, from its choice and the selection in the 3D view.
    pub(crate) fn surface_spot(&self, aim: Aim) -> Option<Spot> {
        let d = self.docs.get(self.active)?;
        // (a reference mesh keeps its own grey: a look is for a solid)
        let selected = d.selected.filter(|(b, _)| !sf_bridge::meshes::is_mesh(*b));
        match aim {
            Aim::Part => Some(Spot::Part),
            Aim::Body => {
                let (b, _) = selected?;
                Some(Spot::Body(d.body(b)?.name.clone()))
            }
            Aim::Face => {
                let (b, el) = selected?;
                let Some(Element::Face(k)) = el else {
                    return None;
                };
                // the part's faces are its bodies' faces one body after another
                let before: usize = d
                    .bodies
                    .iter()
                    .take_while(|x| x.id != b)
                    .map(|x| x.faces.len())
                    .sum();
                Some(Spot::Face {
                    near: d.element_point()?,
                    index: before + k as usize,
                    body: d.body(b)?.name.clone(),
                })
            }
        }
    }

    /// Send a command of the window to the session.
    fn surface_send(&self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
        }
    }

    /// The window that chooses how the surfaces of the part look.
    pub fn appearance_ui(&mut self, ctx: &egui::Context) {
        if !self.appearance_open {
            self.surf = None;
            return;
        }
        let target = self.looks_target();
        // a window for the part in front, made new when another part comes in front
        if let Some(doc) = &target
            && self.surf.as_ref().is_none_or(|s| &s.doc != doc)
        {
            self.surf = Some(SurfaceUi::new(doc.clone()));
            self.surface_send("appearance.list", json!({}));
        }
        let mut open = true;
        let Some(mut s) = self.surf.take().filter(|_| target.is_some()) else {
            self.centred(egui::Window::new("Appearance"))
                .open(&mut open)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("Open a part to choose how it looks.");
                });
            if !open {
                self.appearance_open = false;
            }
            return;
        };
        // the part changed (built again, undone, redone): read what it has again
        let seen = (
            self.docs.get(self.active).map_or(0, |d| d.scene_gen),
            self.live.as_ref().map_or(0, |l| l.undo.len()),
            self.live.as_ref().map_or(0, |l| l.redo.len()),
        );
        if seen != s.seen {
            s.seen = seen;
            s.reread = true;
        }
        let selected = self
            .docs
            .get(self.active)
            .and_then(|d| d.selected)
            .filter(|(b, _)| !sf_bridge::meshes::is_mesh(*b));
        let has_body = selected.is_some();
        let has_face = matches!(selected, Some((_, Some(Element::Face(_)))));
        let spot = self.surface_spot(s.aim);
        let key = spot.as_ref().map(Spot::key).unwrap_or_default();
        if key != s.draft_key {
            s.draft_key = key;
            s.synced = false;
            s.draft = Surface::default();
            s.base = Surface::default();
        }
        if !s.synced
            && s.writes == 0
            && !s.reading
            && !s.reread
            && s.draft == s.base
            && s.surfaces.is_some()
            && let Some(sp) = &spot
        {
            s.load(sp);
            s.synced = true;
        }
        let mut asks: Vec<Ask> = Vec::new();
        // The library list gives up height when the window would not fit in the view (egui
        // would clip the bottom of it, Remove the look among it): the rest of the window is what
        // it was last time less the list, and the list gets what the view has left under the top.
        let library_max = {
            let (area, _) = self.dialog_room();
            match (s.rect, s.library_h) {
                (Some(r), Some(l)) => (area.bottom() - r.top() - (r.height() - l) - 4.0)
                    .clamp(LIBRARY_MIN, LIBRARY_MAX),
                _ => LIBRARY_MAX,
            }
        };
        let shown = self
            .at_view_right(egui::Window::new("Appearance"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new("Put it on").strong());
                ui.horizontal(|ui| {
                    for (aim, label, can) in [
                        (Aim::Part, "Whole part", true),
                        (Aim::Body, "The selected body", has_body),
                        (Aim::Face, "The selected face", has_face),
                    ] {
                        let on = s.aim == aim;
                        let r = ui.add_enabled(can || on, egui::RadioButton::new(on, label));
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::RadioButton, can || on, on, label)
                        });
                        if r.clicked() {
                            s.aim = aim;
                        }
                    }
                });
                let now = spot.as_ref().and_then(|sp| s.now(sp));
                let words = match (&spot, &now) {
                    (None, _) if s.aim == Aim::Face => "Click a face in the 3D view.".to_owned(),
                    (None, _) => "Click a body in the 3D view.".to_owned(),
                    (Some(_), Some((_, e))) => format!("Now: {}", summary(e)),
                    (Some(_), None) => "Now: ...".to_owned(),
                };
                let l = ui.label(RichText::new(words.as_str()).weak());
                l.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Label, true, format!("Look now: {words}"))
                });
                let can = spot.is_some();
                ui.separator();
                ui.label(RichText::new("Library").strong());
                let library = egui::ScrollArea::vertical()
                    .id_salt("surface-library")
                    .max_height(library_max)
                    .show(ui, |ui| {
                        for g in &s.groups {
                            let items: Vec<&LibItem> =
                                s.library.iter().filter(|a| &a.group == g).collect();
                            if items.is_empty() {
                                continue;
                            }
                            ui.label(RichText::new(g.as_str()).weak());
                            for item in items {
                                let chosen = s.draft.appearance.as_deref() == Some(&item.name);
                                let r = swatch_row(ui, item, chosen);
                                let r = crate::tips::on(
                                    r,
                                    "appearance:Apply",
                                    &item.name,
                                    (!can).then_some("Choose where it goes first."),
                                );
                                if r.clicked() && can {
                                    s.draft = Surface {
                                        appearance: Some(item.name.clone()),
                                        colour: None,
                                        texture: None,
                                        opacity: None,
                                        gloss: None,
                                        ..s.draft.clone()
                                    };
                                }
                            }
                        }
                    });
                s.library_h = Some(library.inner_rect.height());
                ui.separator();
                ui.label(RichText::new("Textures").strong());
                if s.textures.is_empty() {
                    ui.label(RichText::new("The part has no textures yet.").weak());
                }
                egui::ScrollArea::vertical()
                    .id_salt("surface-textures")
                    .max_height(70.0)
                    .show(ui, |ui| {
                        for t in &s.textures {
                            let chosen = s.draft.texture.as_deref() == Some(&t.name);
                            let r = ui.selectable_label(
                                chosen,
                                format!("{}   {} x {} px", t.name, t.width, t.height),
                            );
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::SelectableLabel,
                                    true,
                                    chosen,
                                    format!("Texture {}", t.name),
                                )
                            });
                            let r = crate::tips::on(r, "appearance:Apply texture", &t.name, None);
                            if r.clicked() && can {
                                s.draft.texture = Some(t.name.clone());
                            }
                        }
                    });
                let b = ui.button("Import an image...");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Import an image"));
                if crate::tips::on(b, "appearance:Import image", "Import an image", None).clicked()
                {
                    asks.push(Ask::Import);
                }
                ui.separator();
                ui.label(RichText::new("Finish").strong());
                egui::Grid::new("surface-mapping")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Projection");
                        let shown = s.draft.projection.clone();
                        crate::featureui::combo(
                            ui,
                            "Projection",
                            "surface-projection",
                            shown,
                            |ui| {
                                for p in PROJECTIONS {
                                    ui.selectable_value(&mut s.draft.projection, p.to_owned(), p);
                                }
                            },
                        );
                        ui.end_row();
                        for (n, label) in ["Tile size (mm)", "Offset x (mm)", "Offset y (mm)"]
                            .into_iter()
                            .enumerate()
                        {
                            ui.label(label);
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut s.fields[n]).desired_width(80.0),
                            );
                            r.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, label)
                            });
                            if r.changed()
                                && let Some(v) = parse(&s.fields[n])
                            {
                                match n {
                                    0 if v > 0.0 => s.draft.scale_mm = v,
                                    1 => s.draft.offset_mm[0] = v,
                                    2 => s.draft.offset_mm[1] = v,
                                    _ => {}
                                }
                            }
                            ui.end_row();
                        }
                        let effective = now.as_ref().map(|(_, e)| e.clone()).unwrap_or(Value::Null);
                        let sliders: [(&str, f64, f64, f64); 3] = [
                            ("Rotation (degrees)", 0.0, 360.0, s.draft.rotation_deg),
                            (
                                "Opacity",
                                0.0,
                                1.0,
                                s.draft
                                    .opacity
                                    .or(effective["opacity"].as_f64())
                                    .unwrap_or(1.0),
                            ),
                            (
                                "Gloss",
                                0.0,
                                1.0,
                                s.draft.gloss.or(effective["gloss"].as_f64()).unwrap_or(0.4),
                            ),
                        ];
                        for (n, (label, lo, hi, value)) in sliders.into_iter().enumerate() {
                            ui.label(label);
                            let mut v = value;
                            ui.horizontal(|ui| {
                                let mut slider =
                                    egui::Slider::new(&mut v, lo..=hi).show_value(false);
                                slider = if n == 0 {
                                    slider.step_by(1.0)
                                } else {
                                    slider.step_by(0.01)
                                };
                                let r = crate::theme::paint::slider(ui, slider);
                                r.widget_info(|| WidgetInfo::slider(true, v, label));
                                ui.label(if n == 0 {
                                    format!("{v:.0}°")
                                } else {
                                    format!("{:.0}%", v * 100.0)
                                });
                                // the slider rounds what it shows to its step; only a move of
                                // the person's is a change
                                if r.changed() && (v - value).abs() > 1e-6 {
                                    match n {
                                        0 => s.draft.rotation_deg = v,
                                        1 => s.draft.opacity = Some(v),
                                        _ => s.draft.gloss = Some(v),
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    let mut rgb = s.draft.colour.unwrap_or([154, 167, 182]);
                    let r = egui::color_picker::color_edit_button_srgb(ui, &mut rgb);
                    r.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::ColorButton, can, "Pick a colour")
                    });
                    let r = crate::tips::on(r, "appearance:Pick colour", "Pick a colour", None);
                    if r.changed() && can {
                        s.draft.colour = Some(rgb);
                    }
                    let c = ui.add(
                        egui::TextEdit::singleline(&mut self.custom_colour)
                            .desired_width(80.0)
                            .hint_text("#rrggbb"),
                    );
                    c.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Own colour"));
                    let typed = hex(&self.custom_colour);
                    let ok = typed.is_some() && can;
                    let b = ui.add_enabled(ok, egui::Button::new("Use colour"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ok, "Use own colour"));
                    if crate::tips::on(b, "appearance:Use colour", "Use own colour", None).clicked()
                    {
                        s.draft.colour = typed;
                    }
                });
                let has = s.base.says_something() || s.draft.says_something();
                let r = ui.add_enabled(can && has, egui::Button::new("Remove the look"));
                r.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, can && has, "Remove the look")
                });
                if crate::tips::on(
                    r,
                    "appearance:Remove look",
                    "Remove the look",
                    (!has).then_some("This place has no look of its own."),
                )
                .clicked()
                {
                    asks.push(Ask::Clear);
                }
                if !s.note.is_empty() {
                    let colour = if s.note_is_error {
                        crate::theme::tokens_of(ui).danger
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    ui.label(RichText::new(s.note.as_str()).color(colour));
                }
            });
        s.rect = shown.map(|r| r.response.rect);
        let doc = s.doc.clone();
        for a in asks {
            match a {
                Ask::Clear => {
                    if let Some(sp) = &spot {
                        self.surface_send("part.clear_surface", sp.args(&doc));
                        s.writes += 1;
                        s.reread = true;
                        s.synced = false;
                        s.draft = Surface::default();
                        s.base = Surface::default();
                    }
                }
                Ask::Import => {
                    self.surf = Some(s);
                    self.ask_file(crate::files::Purpose::Texture);
                    s = self.surf.take().expect("put back above");
                }
            }
        }
        // a look changed in the window goes to the session, one at a time
        if let Some(sp) = &spot
            && s.writes == 0
            && s.draft != s.base
            && s.draft.says_something()
            && s.draft.problem(|_| true).is_none()
        {
            let mut args = sp.args(&doc);
            if let (Some(a), Ok(Value::Object(m))) =
                (args.as_object_mut(), serde_json::to_value(&s.draft))
            {
                for (k, v) in m {
                    if !v.is_null() {
                        a.insert(k, v);
                    }
                }
            }
            self.surface_send("part.set_surface", args);
            s.base = s.draft.clone();
            s.writes += 1;
            s.sends += 1;
        }
        // and what the part has is read again when nothing is on its way
        if s.reread && !s.reading && s.writes == 0 {
            self.surface_send("part.surfaces", json!({"doc": doc}));
            self.surface_send("texture.list", json!({"doc": doc}));
            s.reading = true;
            s.reread = false;
        }
        if s.writes > 0 || s.reading || s.draft != s.base {
            ctx.request_repaint();
        }
        self.surf = Some(s);
        if !open {
            self.appearance_open = false;
            self.surf = None;
        }
    }

    /// An image picked in the file dialog for a texture: it is kept in the part under the name of
    /// the file (with a number after it when the part has one of that name).
    pub fn appearance_texture_picked(&mut self, path: PathBuf) {
        let Some(s) = self.surf.as_mut() else {
            return;
        };
        let stem = path
            .file_stem()
            .map(|t| t.to_string_lossy().trim().to_owned())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Texture".to_owned());
        let stem: String = stem.chars().take(56).collect();
        let mut name = stem.clone();
        let mut n = 2;
        while s.textures.iter().any(|t| t.name == name) {
            name = format!("{stem} {n}");
            n += 1;
        }
        let args = json!({"doc": s.doc, "path": path.display().to_string(), "name": name});
        s.writes += 1;
        s.note = format!("Importing {name}...");
        s.note_is_error = false;
        self.surface_send("part.import_texture", args);
    }

    /// An answer to a command of the window. True when it was a read the window took (nothing
    /// else needs to see it).
    pub fn surface_answered(&mut self, name: &str, result: &Value) -> bool {
        let Some(s) = self.surf.as_mut() else {
            return false;
        };
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let ours = r["doc"].as_str().is_none_or(|d| d == s.doc);
        match name {
            "appearance.list" => {
                if ok {
                    s.groups = r["groups"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|g| g.as_str().map(str::to_owned))
                        .collect();
                    s.library = r["appearances"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|a| {
                            let c = |i: usize| a["colour"][i].as_u64().unwrap_or(128) as u8;
                            LibItem {
                                name: a["name"].as_str().unwrap_or("?").to_owned(),
                                group: a["group"].as_str().unwrap_or("").to_owned(),
                                colour: [c(0), c(1), c(2)],
                                gloss: a["gloss"].as_f64().unwrap_or(0.0),
                                metallic: a["metallic"].as_f64().unwrap_or(0.0),
                                opacity: a["opacity"].as_f64().unwrap_or(1.0),
                            }
                        })
                        .collect();
                }
                true
            }
            "part.surfaces" if ours => {
                s.reading = false;
                // a read that was on its way while a write went out may be from before it; the
                // answer to the write asks again, and nothing is taken into the draft until then
                if ok {
                    s.surfaces = Some(r.clone());
                    s.synced = false;
                }
                true
            }
            "texture.list" if ours => {
                if ok {
                    s.textures = r["textures"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|t| TexRow {
                            name: t["name"].as_str().unwrap_or("?").to_owned(),
                            width: t["width"].as_u64().unwrap_or(0),
                            height: t["height"].as_u64().unwrap_or(0),
                            used_by: t["used_by"].as_u64().unwrap_or(0),
                        })
                        .collect();
                }
                true
            }
            "part.set_surface" | "part.clear_surface" | "part.import_texture" if ours => {
                s.writes = s.writes.saturating_sub(1);
                s.reread = true;
                if ok {
                    s.note = match name {
                        "part.import_texture" => format!(
                            "Imported {} ({} x {} px)",
                            r["name"].as_str().unwrap_or("?"),
                            r["width"],
                            r["height"]
                        ),
                        "part.clear_surface" => "The look is removed".to_owned(),
                        _ => String::new(),
                    };
                    s.note_is_error = false;
                } else {
                    s.note = result["error"]["message"]
                        .as_str()
                        .unwrap_or("That did not work")
                        .to_owned();
                    s.note_is_error = true;
                    // show what the part really has
                    s.draft = s.base.clone();
                    s.synced = false;
                }
                false
            }
            _ => false,
        }
    }
}

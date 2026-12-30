//! The Look tab and its window (F14.3): how the realistic pictures of the part or assembly in
//! front look. Four pages: *Materials* (the material and appearance windows that are already
//! there), *Lights* (the Light group of the Render window), *Environment* (a sky made in code or
//! a `.hdr` picture, its strength and turn, the background and the floor) and *Camera* (a saved
//! view or the view on the screen). What a page says is kept in the document by `look.set`
//! (`look.clear` takes it all away) and read back by `look.get`; `view.render_realistic`,
//! `view.render_animation` and `anim.render` use it for what they are not told. Nothing is
//! worked out here except the camera of the screen, which is handed to the command.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_viewport::OrbitCamera;

use crate::lightui::{CUSTOM, LampBox, LightUi, MAX_LAMPS, PRESETS};
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "Look";

/// The pages of the window, in order, with the ribbon button that opens each.
pub const PAGES: [(Page, &str); 4] = [
    (Page::Materials, "Materials"),
    (Page::Lights, "Lights"),
    (Page::Environment, "Environment"),
    (Page::Camera, "Camera"),
];

/// The ribbon buttons of the Look tab that open the window (Material, Appearance and Render
/// open their own windows).
pub const BUTTONS: [&str; 3] = ["Lights", "Environment", "Camera"];

/// The skies: what the person reads and the word `look.set` takes (`""`: none, `"file"`: a
/// `.hdr` picture).
pub const SKIES: [(&str, &str); 5] = [
    ("None", ""),
    ("Studio", "studio"),
    ("Day", "day"),
    ("Dusk", "dusk"),
    ("Picture file (.hdr)", "file"),
];

/// The backgrounds, as the Render window has them.
pub const BACKGROUNDS: [(&str, &str); 3] = [
    ("Sky", "sky"),
    ("White", "white"),
    ("Transparent", "transparent"),
];

/// The keys of the tips of the window's own controls (the Lights page uses the Render
/// window's `render:*` tips).
pub fn tip_keys() -> Vec<String> {
    let mut k: Vec<String> = PAGES
        .iter()
        .map(|(_, n)| format!("look:{n} page"))
        .collect();
    for n in [
        "Close",
        "Clear Look",
        "Render",
        "Material",
        "Appearance",
        "Apply light",
        "Sky",
        "Sky picture",
        "Sky strength",
        "Sky turn",
        "Background",
        "Floor",
        "Apply environment",
        "Saved view",
        "Use saved view",
        "Use screen",
        "No camera",
        "Saved Views",
    ] {
        k.push(format!("look:{n}"));
    }
    k
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Materials,
    Lights,
    Environment,
    Camera,
}

/// What the session says a document's Look is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    pub look: Value,
    pub saved_views: Vec<String>,
}

/// The boxes of the Environment page.
#[derive(Debug, Clone, PartialEq)]
pub struct EnvForm {
    /// The place in [`SKIES`].
    pub sky: usize,
    pub path: String,
    /// 0 to 10.
    pub intensity: f64,
    /// 0 to 360 degrees.
    pub rotation: f64,
    /// The place in [`BACKGROUNDS`].
    pub background: usize,
    pub ground: bool,
}

impl Default for EnvForm {
    fn default() -> Self {
        EnvForm {
            sky: 0,
            path: String::new(),
            intensity: 1.0,
            rotation: 0.0,
            background: 0,
            ground: true,
        }
    }
}

/// The window's state.
#[derive(Debug, Clone, Default)]
pub struct LookUi {
    pub open: bool,
    pub page: Page,
    /// What each document (by the session's id) keeps, as last read.
    pub docs: HashMap<String, Known>,
    asked: HashSet<String>,
    pub env: EnvForm,
    /// The saved view chosen on the Camera page.
    pub view: Option<String>,
    /// The Look's light has details the Lights page cannot show (a spot, a colour, a preset
    /// with changes): the page says so, and Apply replaces it.
    pub light_rich: bool,
    pub error: Option<String>,
    /// The last arguments sent to `look.set`, for tests.
    pub last_set: Option<Value>,
}

fn f(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn short(n: f64) -> String {
    let s = format!("{:.1}", (n * 10.0).round() / 10.0);
    s.strip_suffix(".0").map_or(s.clone(), str::to_owned)
}

/// The Light group's boxes for a Look's `lighting`, or None when it has more than they show
/// (a spot, a colour, a lamp's radius, a preset other than custom with changes).
pub fn light_from(l: &Value) -> Option<LightUi> {
    let mut ui = LightUi::default();
    let word = l["preset"].as_str().unwrap_or("daylight");
    ui.preset = PRESETS.iter().position(|(_, w)| *w == word)?;
    let has_changes = !l["sun"].is_null()
        || !l["sky_intensity"].is_null()
        || !l["exposure"].is_null()
        || l["lights"].as_array().is_some_and(|a| !a.is_empty());
    if ui.preset != CUSTOM {
        return (!has_changes).then_some(ui);
    }
    let sun = &l["sun"];
    if !sun["colour"].is_null() {
        return None;
    }
    if let Some(v) = f(&sun["azimuth_deg"]) {
        ui.direction = v;
    }
    if let Some(v) = f(&sun["elevation_deg"]) {
        ui.height = v;
    }
    if let Some(v) = f(&sun["intensity"]) {
        ui.strength = v;
    }
    if let Some(v) = f(&sun["softness"]) {
        ui.softness = v;
    }
    if let Some(v) = f(&l["sky_intensity"]) {
        ui.sky = v;
    }
    if let Some(v) = f(&l["exposure"]) {
        ui.exposure = short(v);
    }
    for lamp in l["lights"].as_array().into_iter().flatten() {
        let simple = lamp["kind"] == json!("point")
            && lamp["colour"].is_null()
            && lamp["radius"].is_null()
            && lamp["target"].is_null();
        let p = lamp["position"].as_array()?;
        if !simple || p.len() != 3 || ui.lamps.len() >= MAX_LAMPS {
            return None;
        }
        let at = |i: usize| p[i].as_f64().map(short);
        ui.lamps.push(LampBox {
            x: at(0)?,
            y: at(1)?,
            z: at(2)?,
            strength: short(f(&lamp["intensity"]).unwrap_or(1.0)),
        });
    }
    Some(ui)
}

/// The Environment page's boxes for a Look.
pub fn env_from(look: &Value) -> EnvForm {
    let mut e = EnvForm::default();
    let env = &look["environment"];
    if let Some(g) = env["generated"].as_str() {
        e.sky = SKIES.iter().position(|(_, w)| *w == g).unwrap_or(0);
    } else if let Some(p) = env["path"].as_str() {
        e.sky = SKIES.len() - 1;
        e.path = p.to_owned();
    }
    if let Some(v) = f(&env["intensity"]) {
        e.intensity = v;
    }
    if let Some(v) = f(&env["rotation_deg"]) {
        e.rotation = v.rem_euclid(360.0);
    }
    if let Some(b) = look["background"].as_str() {
        e.background = BACKGROUNDS.iter().position(|(_, w)| *w == b).unwrap_or(0);
    }
    if let Some(g) = look["ground"].as_bool() {
        e.ground = g;
    }
    e
}

/// The arguments of `look.set` for the Environment page (without `doc`), or what is wrong.
pub fn env_args(e: &EnvForm) -> Result<Value, String> {
    let (_, sky) = SKIES[e.sky.min(SKIES.len() - 1)];
    let (_, background) = BACKGROUNDS[e.background.min(BACKGROUNDS.len() - 1)];
    let mut a = json!({"background": background, "ground": e.ground});
    match sky {
        "" => a["clear"] = json!(["environment"]),
        "file" => {
            let p = e.path.trim();
            if p.is_empty() {
                return Err("Type the path of a .hdr picture, or choose another sky.".into());
            }
            a["environment"] =
                json!({"path": p, "intensity": e.intensity, "rotation_deg": e.rotation});
        }
        g => {
            a["environment"] =
                json!({"generated": g, "intensity": e.intensity, "rotation_deg": e.rotation});
        }
    }
    Ok(a)
}

/// The camera of the screen as `look.set` takes it: eye, target, up and the field of view, or
/// for a parallel view the height its field of view shows at the target.
pub fn screen_camera(c: &OrbitCamera) -> Value {
    let mut v = json!({"eye": c.eye(), "target": c.target, "up": c.up, "fov_deg": c.fov_deg});
    if !c.perspective {
        v["ortho_height"] = json!(2.0 * c.distance * (c.fov_deg.to_radians() / 2.0).tan());
    }
    v
}

/// The words for a Look's camera.
pub fn camera_words(look: &Value) -> String {
    let c = &look["camera"];
    if c.is_null() {
        return "None: pictures use the standard iso view.".into();
    }
    let p = |v: &Value| {
        let a: Vec<String> = v
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| short(x.as_f64().unwrap_or(0.0)))
            .collect();
        a.join(", ")
    };
    let what = match look["camera_name"].as_str() {
        Some(n) => format!("the saved view {n}: "),
        None => String::new(),
    };
    format!("{what}eye {} looking at {}", p(&c["eye"]), p(&c["target"]))
}

impl Shell {
    /// The buttons of the Look tab that open the window. `true`: it was one of them.
    pub fn look_button(&mut self, name: &str) -> bool {
        let Some((page, _)) = PAGES
            .iter()
            .find(|(_, n)| *n == name && BUTTONS.contains(n))
        else {
            return false;
        };
        self.look_open(*page);
        true
    }

    /// Open the window at a page.
    pub fn look_open(&mut self, page: Page) {
        if self.looks_doc().is_none() {
            self.status = "Look: open a part or an assembly first".into();
            return;
        }
        self.look_win.open = true;
        self.look_win.page = page;
        self.look_win.error = None;
        if let Some(id) = self.looks_doc() {
            self.look_ask(&id);
        }
        self.status = "Look: how the realistic pictures of this document look".into();
    }

    /// The document in front, when the session holds it.
    fn looks_doc(&self) -> Option<String> {
        if self.live.is_none() || self.home {
            return None;
        }
        self.docs
            .get(self.active)
            .filter(|d| d.session)
            .and_then(|d| d.id.clone())
    }

    fn look_ask(&mut self, doc: &str) {
        if let Some(l) = &self.live {
            self.look_win.asked.insert(doc.to_owned());
            l.command("look.get", json!({"doc": doc}));
        }
    }

    fn look_send(&mut self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            if name == "look.set" {
                self.look_win.last_set = Some(args.clone());
            }
            l.command(name, args);
        }
    }

    /// An answer that is the window's. True when it was dealt with in full.
    pub fn look_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        if matches!(name, "session.undo" | "session.redo") {
            let known: Vec<String> = self.look_win.asked.iter().cloned().collect();
            for d in known {
                self.look_ask(&d);
            }
            return false;
        }
        if matches!(
            name,
            "view.save" | "view.camera_create" | "view.rename" | "view.delete"
        ) {
            // the saved views the Camera page offers have changed: the Saved Views window
            // deals with the answer itself
            if result["ok"] == json!(true)
                && let Some(d) = result["result"]["doc"].as_str()
                && self.look_win.asked.contains(d)
            {
                let d = d.to_owned();
                self.look_ask(&d);
            }
            return false;
        }
        if name == "look.get" {
            let r = &result["result"];
            if ok && let Some(doc) = r["doc"].as_str() {
                let known = Known {
                    look: r["look"].clone(),
                    saved_views: r["saved_views"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect(),
                };
                if self.looks_doc().as_deref() == Some(doc) {
                    self.look_sync(&known.look);
                }
                self.look_win.docs.insert(doc.to_owned(), known);
            }
            return true;
        }
        if matches!(name, "look.set" | "look.clear") {
            if ok {
                self.look_win.error = None;
                if let Some(d) = result["result"]["doc"].as_str() {
                    let d = d.to_owned();
                    self.look_ask(&d);
                }
                self.status = if name == "look.clear" {
                    "Look: taken away; pictures have the standard look again".into()
                } else {
                    "Look: kept in the document".into()
                };
            } else {
                let e = &result["error"];
                let mut t = e["message"].as_str().unwrap_or("It failed.").to_owned();
                if let Some(h) = e["hint"].as_str() {
                    t.push(' ');
                    t.push_str(h);
                }
                self.look_win.error = Some(t);
            }
            return true;
        }
        false
    }

    /// Fill the Lights and Environment pages and the Render window from a Look just read, so
    /// a picture drawn from the Render window looks as the Look says.
    fn look_sync(&mut self, look: &Value) {
        let lighting = &look["lighting"];
        self.look_win.light_rich = false;
        if lighting.is_null() {
            self.picture_ui.light = LightUi::default();
        } else {
            match light_from(lighting) {
                Some(l) => self.picture_ui.light = l,
                None => self.look_win.light_rich = true,
            }
        }
        self.look_win.env = env_from(look);
        self.picture_ui.background = self.look_win.env.background;
        self.picture_ui.ground = self.look_win.env.ground;
        if look["camera"].is_null() {
            self.look_win.view = None;
        } else if let Some(n) = look["camera_name"].as_str() {
            self.look_win.view = Some(n.to_owned());
        }
    }

    /// The Look window, when it is open.
    pub fn look_ui(&mut self, ctx: &egui::Context) {
        if !self.look_win.open {
            return;
        }
        let Some(doc) = self.looks_doc() else {
            self.look_win.open = false;
            return;
        };
        let known = self.look_win.docs.get(&doc).cloned().unwrap_or_default();
        let current = self.docs[self.active].camera;
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let mut run: Option<&'static str> = None;
        let mut close = false;
        let mut page = self.look_win.page;
        let win = self.centred(egui::Window::new("Look")).resizable(false);
        let head = crate::dialogshell::Head::new("Look")
            .purpose(Some("How the realistic pictures of this document look."))
            .closable();
        // the Light group draws on the Shell, so the window's body is split: the Lights page
        // is drawn by `light_section` inside the closure below through `self`
        let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW), win, &head, |ui| {
            ui.set_width(400.0);
            ui.horizontal(|ui| {
                for (p, name) in PAGES {
                    let r = crate::theme::paint::selectable_row(ui, page == p, name);
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            true,
                            page == p,
                            format!("{name} page"),
                        )
                    });
                    if crate::tips::on(r, &format!("look:{name} page"), name, None).clicked() {
                        page = p;
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| match page {
                    Page::Materials => self.look_materials(ui, &mut run),
                    Page::Lights => self.look_lights(ui, &doc, &mut send),
                    Page::Environment => self.look_environment(ui, &doc, &mut send),
                    Page::Camera => {
                        self.look_camera(ui, &doc, &known, &current, &mut send, &mut run)
                    }
                });
            if let Some(e) = &self.look_win.error {
                ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
            }
            crate::dialogshell::footer(ui, None, |ui| {
                let c = crate::dialogshell::secondary_button(ui, "Close", true);
                if crate::tips::on(c, "look:Close", "Close", None).clicked() {
                    close = true;
                }
                let has = known.look.as_object().is_some_and(|o| !o.is_empty());
                let b = crate::dialogshell::secondary_button(ui, "Clear Look", has);
                let why = (!has).then_some("This document has no Look yet.");
                if crate::tips::on(b, "look:Clear Look", "Clear Look", why).clicked() {
                    send.push(("look.clear", json!({"doc": doc})));
                }
                let r = crate::dialogshell::primary_button(ui, "Render...", true);
                if crate::tips::on(r, "look:Render", "Render...", None).clicked() {
                    run = Some("Render");
                }
            });
        });
        if shown.closed {
            close = true;
        }
        self.look_win.page = page;
        for (n, a) in send {
            self.look_send(n, a);
        }
        if close {
            self.look_win.open = false;
        }
        if let Some(name) = run {
            if name == "Render" {
                // the Render window draws from the Look's camera when the Look has one
                if !known.look["camera"].is_null()
                    && let Some(i) = crate::renderui::VIEWS
                        .iter()
                        .position(|(_, w)| *w == "look")
                {
                    self.picture_ui.view = i;
                }
            }
            self.run_command(name);
        }
    }

    fn look_materials(&mut self, ui: &mut egui::Ui, run: &mut Option<&'static str>) {
        ui.label(
            RichText::new(
                "A picture shows each body in its material and appearance, kept in the document.",
            )
            .color(crate::theme::tokens_of(ui).text_muted),
        );
        egui::Grid::new("look_materials")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Material");
                ui.label(self.material_words());
                ui.end_row();
                ui.label("Appearance");
                ui.label(self.appearance_words());
                ui.end_row();
            });
        ui.horizontal(|ui| {
            for (label, key, what) in [
                ("Material...", "look:Material", "Material"),
                ("Appearance...", "look:Appearance", "Appearance"),
            ] {
                let b = crate::dialogshell::secondary_button(ui, label, true);
                if crate::tips::on(b, key, label, None).clicked() {
                    *run = Some(what);
                }
            }
        });
    }

    fn look_lights(&mut self, ui: &mut egui::Ui, doc: &str, send: &mut Vec<(&'static str, Value)>) {
        if self.look_win.light_rich {
            ui.label(
                RichText::new(
                    "The Look's light has spots or colours this page cannot show. Apply replaces it.",
                )
                .color(crate::theme::tokens_of(ui).text_muted),
            );
        }
        self.light_section(ui);
        ui.horizontal(|ui| {
            let ok = self.picture_ui.light.lighting();
            let can = ok.is_ok();
            let b = crate::dialogshell::secondary_button(ui, "Apply light", can);
            let why = (!can).then_some("A box does not hold a number in its range.");
            if crate::tips::on(b, "look:Apply light", "Apply light", why).clicked()
                && let Ok(l) = ok
            {
                send.push(("look.set", json!({"doc": doc, "lighting": l})));
            }
        });
    }

    fn look_environment(
        &mut self,
        ui: &mut egui::Ui,
        doc: &str,
        send: &mut Vec<(&'static str, Value)>,
    ) {
        let e = &mut self.look_win.env;
        egui::Grid::new("look_env").num_columns(2).show(ui, |ui| {
            ui.label("Sky");
            let r = egui::ComboBox::from_id_salt("look_sky")
                .selected_text(SKIES[e.sky.min(SKIES.len() - 1)].0)
                .show_ui(ui, |ui| {
                    for (i, (name, _)) in SKIES.iter().enumerate() {
                        ui.selectable_value(&mut e.sky, i, *name);
                    }
                });
            r.response
                .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Sky"));
            crate::tips::on(r.response, "look:Sky", "Sky", None);
            ui.end_row();
            if SKIES[e.sky.min(SKIES.len() - 1)].1 == "file" {
                ui.label("Picture");
                let t = ui.add(egui::TextEdit::singleline(&mut e.path).desired_width(220.0));
                t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Sky picture"));
                crate::tips::on(t, "look:Sky picture", "Picture", None);
                ui.end_row();
            }
            if e.sky != 0 {
                for (label, key, value, range, shown) in [
                    (
                        "Sky strength",
                        "look:Sky strength",
                        &mut e.intensity,
                        0.0..=10.0,
                        (|v: f64| format!("{v:.2}")) as fn(f64) -> String,
                    ),
                    (
                        "Sky turn",
                        "look:Sky turn",
                        &mut e.rotation,
                        0.0..=360.0,
                        |v: f64| format!("{v:.0}°"),
                    ),
                ] {
                    ui.label(label);
                    ui.horizontal(|ui| {
                        let r = crate::theme::paint::slider(
                            ui,
                            egui::Slider::new(value, range).show_value(false),
                        );
                        let v = *value;
                        r.widget_info(|| WidgetInfo::slider(true, v, label));
                        crate::tips::on(r, key, label, None);
                        ui.label(shown(*value));
                    });
                    ui.end_row();
                }
            }
            ui.label("Background");
            let r = egui::ComboBox::from_id_salt("look_background")
                .selected_text(BACKGROUNDS[e.background.min(BACKGROUNDS.len() - 1)].0)
                .show_ui(ui, |ui| {
                    for (i, (name, _)) in BACKGROUNDS.iter().enumerate() {
                        ui.selectable_value(&mut e.background, i, *name);
                    }
                });
            r.response
                .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Background"));
            crate::tips::on(r.response, "look:Background", "Background", None);
            ui.end_row();
            ui.label("");
            let c = crate::theme::paint::checkbox(ui, &mut e.ground, "Floor");
            let g = e.ground;
            c.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, g, "Floor"));
            crate::tips::on(c, "look:Floor", "Floor", None);
            ui.end_row();
        });
        let args = env_args(&self.look_win.env);
        if let Err(m) = &args {
            ui.label(RichText::new(m.as_str()).color(crate::theme::tokens_of(ui).danger));
        }
        let can = args.is_ok();
        let b = crate::dialogshell::secondary_button(ui, "Apply environment", can);
        let why = (!can).then_some("Type the path of a .hdr picture first.");
        if crate::tips::on(b, "look:Apply environment", "Apply environment", why).clicked()
            && let Ok(mut a) = args
        {
            a["doc"] = json!(doc);
            send.push(("look.set", a));
        }
    }

    fn look_camera(
        &mut self,
        ui: &mut egui::Ui,
        doc: &str,
        known: &Known,
        current: &OrbitCamera,
        send: &mut Vec<(&'static str, Value)>,
        run: &mut Option<&'static str>,
    ) {
        ui.label(format!("Camera: {}", camera_words(&known.look)));
        ui.horizontal(|ui| {
            ui.label("Saved view");
            let chosen = self
                .look_win
                .view
                .clone()
                .filter(|v| known.saved_views.contains(v));
            let r = egui::ComboBox::from_id_salt("look_saved_view")
                .selected_text(chosen.clone().unwrap_or_else(|| "(choose)".into()))
                .show_ui(ui, |ui| {
                    for n in &known.saved_views {
                        ui.selectable_value(&mut self.look_win.view, Some(n.clone()), n.as_str());
                    }
                });
            r.response
                .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Saved view"));
            crate::tips::on(r.response, "look:Saved view", "Saved view", None);
            let can = chosen.is_some();
            let b = crate::dialogshell::secondary_button(ui, "Use saved view", can);
            let why = (!can).then_some("Choose a saved view first (Saved Views keeps them).");
            if crate::tips::on(b, "look:Use saved view", "Use saved view", why).clicked()
                && let Some(n) = chosen
            {
                send.push(("look.set", json!({"doc": doc, "camera_view": n})));
            }
        });
        if known.saved_views.is_empty() {
            ui.label(
                RichText::new("No views are saved in this document yet.")
                    .color(crate::theme::tokens_of(ui).text_muted),
            );
        }
        ui.horizontal_wrapped(|ui| {
            let b = crate::dialogshell::secondary_button(ui, "Use the view on the screen", true);
            if crate::tips::on(b, "look:Use screen", "Use the view on the screen", None).clicked() {
                send.push((
                    "look.set",
                    json!({"doc": doc, "camera": screen_camera(current)}),
                ));
            }
            let has = !known.look["camera"].is_null();
            let b = crate::dialogshell::secondary_button(ui, "No camera", has);
            let why = (!has).then_some("The Look has no camera.");
            if crate::tips::on(b, "look:No camera", "No camera", why).clicked() {
                send.push(("look.set", json!({"doc": doc, "clear": ["camera"]})));
            }
            let b = crate::dialogshell::secondary_button(ui, "Saved Views...", true);
            if crate::tips::on(b, "look:Saved Views", "Saved Views...", None).clicked() {
                *run = Some("Saved Views");
            }
        });
    }
}

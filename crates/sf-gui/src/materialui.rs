//! The Materials window: the library of materials with what each one is (density, stiffness,
//! strength, thermal data) and how it looks (colour, roughness, metal and a pattern drawn in
//! code), the person's own materials kept on disk, and the two ways to use one: make the part of
//! it (`part.set_material`, which gives the mass), or paint its look on the part, a body or a face
//! (`part.set_surface` with `material`, an appearance override that changes no mass).

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, WidgetInfo, WidgetType};
use serde_json::json;
use sf_core::appearances::{DEFAULT_PATTERN_MM, Pattern};
use sf_part::commands::materials::{UserMaterial, delete_user, user_materials};

use crate::shell::Shell;
use crate::surfaceui::Aim;

/// One row of the list, library or own.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    pub category: String,
    pub own: bool,
    /// kg/m3.
    pub density: f64,
    pub colour: [u8; 3],
    pub pattern: Pattern,
}

/// What the form for an own material holds, as typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    pub name: String,
    pub category: String,
    pub density: String,
    pub youngs: String,
    pub poisson: String,
    pub yield_mpa: String,
    pub tensile: String,
    pub expansion: String,
    pub conductivity: String,
    pub heat: String,
    pub colour: String,
    pub roughness: f64,
    pub metallic: bool,
    pub pattern: String,
    pub pattern_mm: String,
    pub notes: String,
}

/// A density in kg/m3 as it is read: whole when it is whole.
pub fn kg(d: f64) -> String {
    if (d - d.round()).abs() < 1e-6 {
        format!("{:.0}", d.round())
    } else {
        format!("{d}")
    }
}

fn num(v: Option<f64>) -> String {
    v.map(|x| format!("{x}")).unwrap_or_default()
}

fn parse(t: &str) -> Result<Option<f64>, ()> {
    let t = t.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(Some)
        .ok_or(())
}

impl Draft {
    fn blank() -> Draft {
        Draft {
            colour: "#9aa7b6".into(),
            roughness: 0.45,
            pattern: "none".into(),
            ..Draft::default()
        }
    }

    /// The form filled from a material (a library one gives the typical values to start from).
    pub fn from_name(name: &str) -> Option<Draft> {
        if let Some(u) = user_materials().into_iter().find(|u| u.name == name) {
            return Some(Draft {
                name: u.name,
                category: u.category,
                density: num(Some(u.density_kg_m3)),
                youngs: num(u.youngs_modulus_gpa),
                poisson: num(u.poisson_ratio),
                yield_mpa: num(u.yield_strength_mpa),
                tensile: num(u.tensile_strength_mpa),
                expansion: num(u.thermal_expansion),
                conductivity: num(u.thermal_conductivity),
                heat: num(u.specific_heat),
                colour: u.colour,
                roughness: u.roughness,
                metallic: u.metallic,
                pattern: u.pattern,
                pattern_mm: num(u.pattern_scale_mm),
                notes: u.notes,
            });
        }
        let m = sf_core::materials::material(name)?;
        let a = sf_core::materials::appearance(m.appearance);
        Some(Draft {
            name: format!("{name} (own)"),
            category: m.category.to_owned(),
            density: kg(m.density * 1000.0),
            youngs: num(Some(m.youngs_modulus)),
            poisson: num(Some(m.poisson_ratio)),
            yield_mpa: num(Some(m.yield_strength)),
            tensile: num(Some(m.tensile_strength)),
            expansion: num(Some(m.thermal_expansion)),
            colour: a.map_or("#9aa7b6".into(), |a| a.colour.to_owned()),
            roughness: a.map_or(0.45, |a| a.roughness),
            metallic: a.is_some_and(|a| a.metallic),
            pattern: "none".into(),
            ..Draft::default()
        })
    }

    /// The material this says, or a sentence on what is wrong with it.
    pub fn material(&self) -> Result<UserMaterial, String> {
        let n = |t: &str, what: &str| parse(t).map_err(|()| format!("{what} must be a number."));
        let density = n(&self.density, "The density")?
            .ok_or_else(|| "Type a density in kg/m3.".to_owned())?;
        let m = UserMaterial {
            name: self.name.trim().to_owned(),
            category: self.category.trim().to_owned(),
            density_kg_m3: density,
            youngs_modulus_gpa: n(&self.youngs, "Young's modulus")?,
            poisson_ratio: n(&self.poisson, "Poisson's ratio")?,
            yield_strength_mpa: n(&self.yield_mpa, "The yield strength")?,
            tensile_strength_mpa: n(&self.tensile, "The tensile strength")?,
            thermal_expansion: n(&self.expansion, "The thermal expansion")?,
            thermal_conductivity: n(&self.conductivity, "The conductivity")?,
            specific_heat: n(&self.heat, "The specific heat")?,
            colour: self.colour.trim().to_owned(),
            roughness: self.roughness,
            metallic: self.metallic,
            pattern: self.pattern.clone(),
            pattern_scale_mm: n(&self.pattern_mm, "The pattern size")?,
            notes: self.notes.trim().to_owned(),
        };
        match m.problem() {
            Some(p) => Err(p),
            None => Ok(m),
        }
    }
}

/// The state of the window.
pub struct MaterialsUi {
    pub filter: String,
    pub selected: Option<String>,
    pub draft: Draft,
    pub aim: Aim,
    pub note: String,
    pub note_is_error: bool,
    pub rect: Option<Rect>,
}

impl MaterialsUi {
    pub fn new(current: &str) -> MaterialsUi {
        MaterialsUi {
            filter: String::new(),
            selected: (!current.is_empty()).then(|| current.to_owned()),
            draft: Draft::blank(),
            aim: Aim::Part,
            note: String::new(),
            note_is_error: false,
            rect: None,
        }
    }
}

fn rgb(hex: &str) -> [u8; 3] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x9aa7b6);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Every row: the library's, then the person's own.
pub fn rows() -> Vec<Row> {
    let mut v: Vec<Row> = sf_core::materials::MATERIALS
        .iter()
        .map(|m| {
            let look = sf_part::commands::materials::look_of(m.name);
            Row {
                name: m.name.to_owned(),
                category: m.category.to_owned(),
                own: false,
                density: m.density * 1000.0,
                colour: look.map_or([154, 167, 182], |l| l.colour),
                pattern: look.and_then(|l| l.pattern).map_or(Pattern::None, |p| p.0),
            }
        })
        .collect();
    v.extend(user_materials().into_iter().map(|u| Row {
        colour: rgb(&u.colour),
        pattern: Pattern::from_id(&u.pattern).unwrap_or(Pattern::None),
        category: if u.category.is_empty() {
            "Own".to_owned()
        } else {
            u.category.clone()
        },
        name: u.name,
        own: true,
        density: u.density_kg_m3,
    }));
    v
}

/// A little square of a material: its colour with the pattern drawn over it, made in code.
pub fn paint_swatch(painter: &egui::Painter, r: Rect, colour: [u8; 3], pattern: Pattern) {
    let base = Color32::from_rgb(colour[0], colour[1], colour[2]);
    painter.rect_filled(r, 3.0, base);
    let shade = |k: f32| {
        let f = |c: u8| (f32::from(c) * k).clamp(0.0, 255.0) as u8;
        Color32::from_rgb(f(colour[0]), f(colour[1]), f(colour[2]))
    };
    let hash = |a: u32, b: u32| {
        let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA6B);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        (h >> 8) as f32 / 16_777_216.0
    };
    let (w, h) = (r.width(), r.height());
    match pattern {
        Pattern::None => {}
        Pattern::Brushed => {
            let lines = (h / 2.0) as u32;
            for k in 0..lines {
                let y = r.top() + k as f32 * 2.0 + 1.0;
                let k2 = 0.85 + 0.3 * hash(k, 7);
                painter.line_segment(
                    [Pos2::new(r.left(), y), Pos2::new(r.right(), y)],
                    Stroke::new(1.0, shade(k2)),
                );
            }
        }
        Pattern::WoodGrain => {
            let lines = (w / 2.0) as u32;
            for k in 0..lines {
                let x = r.left() + k as f32 * 2.0 + 1.0;
                let wave = ((k as f32) * 0.7).sin() * 0.12 + 0.88;
                let k2 = wave + 0.1 * hash(k, 3);
                painter.line_segment(
                    [Pos2::new(x, r.top()), Pos2::new(x, r.bottom())],
                    Stroke::new(1.0, shade(k2)),
                );
            }
        }
        Pattern::Checker => {
            let n = 4;
            let s = w / n as f32;
            for i in 0..n {
                for j in 0..n {
                    if (i + j) % 2 == 0 {
                        let sq = Rect::from_min_size(
                            Pos2::new(r.left() + i as f32 * s, r.top() + j as f32 * s),
                            egui::vec2(s, s),
                        );
                        painter.rect_filled(sq, 0.0, shade(0.72));
                    }
                }
            }
        }
        Pattern::Noise => {
            for i in 0..(w as u32 / 2) {
                for j in 0..(h as u32 / 2) {
                    let k = 0.8 + 0.4 * hash(i, j);
                    let at = Pos2::new(r.left() + i as f32 * 2.0, r.top() + j as f32 * 2.0);
                    painter.rect_filled(
                        Rect::from_min_size(at, egui::vec2(2.0, 2.0)),
                        0.0,
                        shade(k),
                    );
                }
            }
        }
    }
    painter.rect_stroke(
        r,
        3.0,
        Stroke::new(1.0, crate::theme::tokens(painter.ctx()).border_strong),
        egui::StrokeKind::Inside,
    );
}

/// A labelled one-line field with its tip.
fn field(ui: &mut egui::Ui, label: &str, buf: &mut String, key: &str, width: f32) {
    ui.horizontal(|ui| {
        ui.label(label);
        let r = ui.add(egui::TextEdit::singleline(buf).desired_width(width));
        let said = format!("Material {label}");
        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, &said));
        crate::tips::on(r, key, label, None);
    });
}

fn property_lines(name: &str) -> Vec<(String, String)> {
    let own = user_materials().into_iter().find(|u| u.name == name);
    let some = |v: Option<f64>, unit: &str| v.map_or("-".to_owned(), |x| format!("{x} {unit}"));
    if let Some(u) = own {
        return vec![
            ("Density".into(), format!("{} kg/m3", kg(u.density_kg_m3))),
            ("Young's modulus".into(), some(u.youngs_modulus_gpa, "GPa")),
            ("Poisson's ratio".into(), some(u.poisson_ratio, "")),
            ("Yield strength".into(), some(u.yield_strength_mpa, "MPa")),
            (
                "Tensile strength".into(),
                some(u.tensile_strength_mpa, "MPa"),
            ),
            (
                "Thermal expansion".into(),
                some(u.thermal_expansion, "1e-6/K"),
            ),
            (
                "Conductivity".into(),
                some(u.thermal_conductivity, "W/(m K)"),
            ),
            ("Specific heat".into(), some(u.specific_heat, "J/(kg K)")),
        ];
    }
    let Some(m) = sf_core::materials::material(name) else {
        return vec![];
    };
    vec![
        (
            "Density".into(),
            format!("{} kg/m3", kg(m.density * 1000.0)),
        ),
        (
            "Young's modulus".into(),
            format!("{} GPa", m.youngs_modulus),
        ),
        ("Poisson's ratio".into(), format!("{}", m.poisson_ratio)),
        ("Yield strength".into(), format!("{} MPa", m.yield_strength)),
        (
            "Tensile strength".into(),
            format!("{} MPa", m.tensile_strength),
        ),
        (
            "Thermal expansion".into(),
            format!("{} 1e-6/K", m.thermal_expansion),
        ),
    ]
}

impl Shell {
    /// The Materials window.
    pub fn materials_ui(&mut self, ctx: &egui::Context) {
        if !self.materials_open {
            self.materials = None;
            return;
        }
        let target = self.looks_target();
        let current = target
            .as_ref()
            .and_then(|_| self.docs.get(self.active))
            .map(|d| d.material.clone())
            .unwrap_or_default();
        let mut s = self
            .materials
            .take()
            .unwrap_or_else(|| MaterialsUi::new(&current));
        let selected_at = self.docs.get(self.active).and_then(|d| d.selected);
        let has_body = selected_at.is_some();
        let has_face = matches!(selected_at, Some((_, Some(sf_viewport::Element::Face(_)))));
        let mut open = true;
        let mut make: Option<String> = None;
        let mut paint: Option<(String, Aim)> = None;
        let head = crate::dialogshell::Head::new("Materials")
            .purpose(crate::dialogshell::purpose_of("Materials"))
            .closable();
        let win = self
            .centred_fitting(
                ctx,
                egui::Window::new("Materials"),
                egui::Id::new("Materials"),
            )
            .default_width(560.0);
        let shown = crate::dialogshell::show(ctx, egui::Id::new("Materials"), win, &head, |ui| {
            let f = ui.add(egui::TextEdit::singleline(&mut s.filter).hint_text("Search"));
            f.widget_info(|| {
                WidgetInfo::labeled(WidgetType::TextEdit, true, "Search the material library")
            });
            crate::tips::on(f, "materials:Search", "Search", None);
            let q = s.filter.to_lowercase();
            let rows = rows();
            ui.horizontal_top(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("materials-list")
                    .max_height(260.0)
                    .max_width(250.0)
                    .show(ui, |ui| {
                        ui.set_min_width(240.0);
                        let mut category = String::new();
                        for row in rows.iter().filter(|r| {
                            q.is_empty()
                                || r.name.to_lowercase().contains(&q)
                                || r.category.to_lowercase().contains(&q)
                        }) {
                            if row.category != category {
                                category.clone_from(&row.category);
                                ui.label(RichText::new(&category).weak());
                            }
                            let on = s.selected.as_deref() == Some(row.name.as_str());
                            let w = ui.available_width();
                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(w, 20.0), Sense::click());
                            let words = format!("{} {} kg/m3", row.name, kg(row.density));
                            resp.widget_info(|| {
                                WidgetInfo::selected(WidgetType::SelectableLabel, true, on, &words)
                            });
                            if ui.is_rect_visible(rect) {
                                if on || resp.hovered() {
                                    let vis = ui.style().interact_selectable(&resp, on);
                                    ui.painter().rect_filled(rect, 3.0, vis.weak_bg_fill);
                                }
                                let sw = Rect::from_min_size(
                                    rect.min + egui::vec2(2.0, 2.0),
                                    egui::vec2(16.0, 16.0),
                                );
                                paint_swatch(ui.painter(), sw, row.colour, row.pattern);
                                let label = if row.own {
                                    format!("{} (own)", row.name)
                                } else {
                                    row.name.clone()
                                };
                                ui.painter().text(
                                    egui::pos2(sw.right() + 6.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    label,
                                    egui::TextStyle::Body.resolve(ui.style()),
                                    ui.visuals().text_color(),
                                );
                            }
                            if resp.clicked() {
                                s.selected = Some(row.name.clone());
                            }
                        }
                    });
                ui.vertical(|ui| {
                    let Some(name) = s.selected.clone() else {
                        ui.label("Choose a material in the list.");
                        return;
                    };
                    let row = rows.iter().find(|r| r.name == name);
                    ui.horizontal(|ui| {
                        if let Some(row) = row {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(48.0, 48.0), Sense::hover());
                            paint_swatch(ui.painter(), rect, row.colour, row.pattern);
                        }
                        ui.label(RichText::new(&name).strong());
                    });
                    egui::Grid::new("materials-props")
                        .num_columns(2)
                        .show(ui, |ui| {
                            for (k, v) in property_lines(&name) {
                                ui.label(RichText::new(k).weak());
                                ui.label(v);
                                ui.end_row();
                            }
                        });
                    let why = target.is_none().then_some("Open a part first.");
                    if crate::tips::button(
                        ui,
                        "Make the part of it",
                        Some("Make the part of this material"),
                        "materials:Make",
                        why,
                    )
                    .clicked()
                    {
                        make = Some(name.clone());
                    }
                    ui.horizontal(|ui| {
                        for (aim, label, can) in [
                            (Aim::Part, "Whole part", true),
                            (Aim::Body, "Selected body", has_body),
                            (Aim::Face, "Selected face", has_face),
                        ] {
                            let on = s.aim == aim;
                            let r = ui.add_enabled(can || on, egui::RadioButton::new(on, label));
                            r.widget_info(|| {
                                WidgetInfo::selected(WidgetType::RadioButton, can || on, on, label)
                            });
                            if r.clicked() {
                                s.aim = aim;
                            }
                            crate::tips::on(
                                r,
                                "materials:Aim",
                                label,
                                (!can).then_some("Select one in the 3D view first."),
                            );
                        }
                    });
                    let why = target.is_none().then_some("Open a part first.");
                    if crate::tips::button(
                        ui,
                        "Paint its look",
                        Some("Paint the look of this material"),
                        "materials:Paint",
                        why,
                    )
                    .clicked()
                    {
                        paint = Some((name.clone(), s.aim));
                    }
                    if crate::tips::button(
                        ui,
                        "Start own material from it",
                        Some("Start an own material from this one"),
                        "materials:Copy",
                        None,
                    )
                    .clicked()
                        && let Some(d) = Draft::from_name(&name)
                    {
                        s.draft = d;
                        s.note = "Filled the form below; change it and keep it.".into();
                        s.note_is_error = false;
                    }
                });
            });
            crate::dialogshell::section(ui, "Your own");
            field(ui, "Name", &mut s.draft.name, "materials:Name", 160.0);
            field(
                ui,
                "Density (kg/m3)",
                &mut s.draft.density,
                "materials:Density",
                80.0,
            );
            ui.horizontal(|ui| {
                field(ui, "E (GPa)", &mut s.draft.youngs, "materials:Youngs", 60.0);
                field(
                    ui,
                    "Poisson",
                    &mut s.draft.poisson,
                    "materials:Poisson",
                    50.0,
                );
            });
            ui.horizontal(|ui| {
                field(
                    ui,
                    "Yield (MPa)",
                    &mut s.draft.yield_mpa,
                    "materials:Yield",
                    60.0,
                );
                field(
                    ui,
                    "Tensile (MPa)",
                    &mut s.draft.tensile,
                    "materials:Tensile",
                    60.0,
                );
            });
            ui.horizontal(|ui| {
                field(
                    ui,
                    "Expansion (1e-6/K)",
                    &mut s.draft.expansion,
                    "materials:Expansion",
                    50.0,
                );
                field(
                    ui,
                    "Conductivity (W/mK)",
                    &mut s.draft.conductivity,
                    "materials:Conductivity",
                    50.0,
                );
                field(
                    ui,
                    "Heat (J/kgK)",
                    &mut s.draft.heat,
                    "materials:Heat",
                    50.0,
                );
            });
            ui.horizontal(|ui| {
                field(ui, "Colour", &mut s.draft.colour, "materials:Colour", 70.0);
                ui.label("Roughness");
                let r = crate::theme::paint::slider(
                    ui,
                    egui::Slider::new(&mut s.draft.roughness, 0.0..=1.0),
                );
                r.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Slider, true, "Material roughness")
                });
                crate::tips::on(r, "materials:Roughness", "Roughness", None);
                let r = crate::theme::paint::checkbox(ui, &mut s.draft.metallic, "Metal");
                crate::tips::on(r, "materials:Metal", "Metal", None);
            });
            ui.horizontal(|ui| {
                ui.label("Pattern");
                let before = s.draft.pattern.clone();
                let combo = egui::ComboBox::from_id_salt("materials-pattern")
                    .selected_text(before.as_str())
                    .show_ui(ui, |ui| {
                        for p in Pattern::ALL {
                            ui.selectable_value(&mut s.draft.pattern, p.id().to_owned(), p.id());
                        }
                    });
                combo.response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::ComboBox, true, "Material pattern")
                });
                crate::tips::on(combo.response, "materials:Pattern", "Pattern", None);
                field(
                    ui,
                    "Size (mm)",
                    &mut s.draft.pattern_mm,
                    "materials:Pattern size",
                    50.0,
                );
                let (rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::hover());
                paint_swatch(
                    ui.painter(),
                    rect,
                    rgb(&s.draft.colour),
                    Pattern::from_id(&s.draft.pattern).unwrap_or(Pattern::None),
                );
            });
            ui.horizontal(|ui| {
                if crate::tips::button(
                    ui,
                    "Keep",
                    Some("Keep the own material"),
                    "materials:Keep",
                    None,
                )
                .clicked()
                {
                    match s.draft.material().and_then(|m| {
                        let name = m.name.clone();
                        sf_part::commands::materials::save_user(m)
                            .map(|_| name)
                            .map_err(|e| e.message.clone())
                    }) {
                        Ok(name) => {
                            s.note = format!("Kept {name} in your library.");
                            s.note_is_error = false;
                            s.selected = Some(name);
                        }
                        Err(e) => {
                            s.note = e;
                            s.note_is_error = true;
                        }
                    }
                }
                let own_sel = s
                    .selected
                    .as_ref()
                    .filter(|n| user_materials().iter().any(|u| &u.name == *n))
                    .cloned();
                let why = own_sel
                    .is_none()
                    .then_some("Choose one of your own materials first.");
                if crate::tips::button(
                    ui,
                    "Delete",
                    Some("Delete the own material"),
                    "materials:Delete",
                    why,
                )
                .clicked()
                    && let Some(n) = own_sel
                {
                    match delete_user(&n) {
                        Ok(_) => {
                            s.note = format!("Deleted {n}.");
                            s.note_is_error = false;
                            s.selected = None;
                        }
                        Err(e) => {
                            s.note = e.message.clone();
                            s.note_is_error = true;
                        }
                    }
                }
                if !s.note.is_empty() {
                    let c = if s.note_is_error {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    ui.label(RichText::new(&s.note).color(c));
                }
            });
        });
        s.rect = shown.rect;
        if shown.closed {
            open = false;
        }
        if let (Some(name), Some(doc)) = (make, target.clone()) {
            if let Some(l) = &self.live {
                l.command("part.set_material", json!({"doc": doc, "material": name}));
            }
            self.status = format!("Made of {name}...");
        }
        if let (Some((name, aim)), Some(_)) = (paint, target.clone()) {
            if let Some(spot) = self.surface_spot(aim) {
                let doc = target.clone().unwrap_or_default();
                let mut args = spot.args(&doc);
                args["material"] = json!(name);
                if let Some(l) = &self.live {
                    l.command("part.set_surface", args);
                }
                self.status = format!("Painted the look of {name}...");
            } else {
                self.status = "Select a body or a face in the 3D view first".into();
            }
        }
        let _ = DEFAULT_PATTERN_MM;
        if open {
            self.materials = Some(s);
        } else {
            self.materials_open = false;
            self.materials = None;
        }
    }
}

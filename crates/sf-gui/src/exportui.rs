//! The export window of the File tab: what Export STL and Export STEP ask before the file
//! dialog. For a mesh: the format (binary STL, text STL, 3MF) and the quality (Coarse, Normal,
//! Fine); for STEP: what will be in the file (a part with its name and colours, or an assembly
//! as a product structure). Both say which unit the file is in, since STL has none. Then
//! A mesh also takes its own tolerance, and 3MF a unit and a colour. Export PNG asks for the
//! size: of the 3D picture of a part (width and height in pixels), or of a drawing sheet
//! (resolution in dots to the inch, or width in pixels). Then "Choose file..." opens the file
//! dialog, and the command takes the choices made here (`export_args`). The status line says
//! what was written (`written`).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_assembly::cad_export::Quality;
use sf_core::model::DocKind;
use sf_core::units::LengthUnit;

use crate::files::Purpose;
use crate::shell::Shell;

/// The id of the window.
pub const WINDOW: &str = "Export";

/// The tip keys of the window's own controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 10] = [
    "export:Format",
    "export:Quality",
    "export:Choose file",
    "export:Tolerance",
    "export:3MF unit",
    "export:Colour",
    "export:PNG size by",
    "export:PNG dpi",
    "export:PNG width",
    "export:PNG height",
];

/// The units a 3MF file can say its numbers are in: what the command takes, and what the list
/// says.
pub const UNITS_3MF: [(&str, &str); 6] = [
    ("mm", "Millimetres"),
    ("cm", "Centimetres"),
    ("m", "Metres"),
    ("inch", "Inches"),
    ("ft", "Feet"),
    ("micron", "Microns"),
];

/// The one-line note on colours in the STEP export of a part (`docs/KNOWN-LIMITS.md`).
pub const FACE_COLOUR_NOTE: &str =
    "Colours painted on single faces are not written; each body keeps its own colour.";

/// The line on what a STEP file of an assembly holds.
pub const ASSEMBLY_NOTE: &str = "Written as a STEP assembly: each part once with its name and colour, every visible component an instance placed where it is. A sub-assembly is written as one part holding its solids.";

/// Which export the window is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    /// STL or 3MF of a part.
    Mesh,
    /// STEP of a part or an assembly.
    Step,
    /// A PNG of the 3D view of a part, or of a drawing sheet.
    Picture,
}

/// The mesh formats, as the window lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeshFormat {
    #[default]
    StlBinary,
    StlText,
    ThreeMf,
}

impl MeshFormat {
    pub const ALL: [MeshFormat; 3] = [
        MeshFormat::StlBinary,
        MeshFormat::StlText,
        MeshFormat::ThreeMf,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MeshFormat::StlBinary => "STL (binary)",
            MeshFormat::StlText => "STL (text)",
            MeshFormat::ThreeMf => "3MF",
        }
    }

    /// The file dialog it asks with.
    pub fn purpose(self) -> Purpose {
        match self {
            MeshFormat::StlBinary | MeshFormat::StlText => Purpose::PartStl,
            MeshFormat::ThreeMf => Purpose::Part3mf,
        }
    }
}

/// The window, while it is open, and what was chosen in it (kept for the next time).
#[derive(Debug, Clone, Default)]
pub struct ExportState {
    pub open: Option<ExportKind>,
    pub format: MeshFormat,
    pub quality: Quality,
    /// Mesh tolerance in millimetres; blank takes the quality.
    pub tolerance: String,
    /// The 3MF unit, an index of `UNITS_3MF`.
    pub unit: usize,
    /// The 3MF colour as `#rrggbb`; blank writes none.
    pub colour: String,
    /// A drawing PNG by width in pixels instead of dots to the inch.
    pub by_width: bool,
    /// Blank: 150 dots to the inch.
    pub dpi: String,
    /// Width in pixels (blank: the default).
    pub width: String,
    /// Height in pixels of a picture of a part (blank: the default).
    pub height: String,
}

/// The number in a box: nothing when blank, a comma is a point.
fn typed(text: &str) -> Option<Result<f64, ()>> {
    let t = text.trim().replace(',', ".");
    (!t.is_empty()).then(|| t.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(()))
}

fn in_range(text: &str, lo: f64, hi: f64, what: &str) -> Result<Option<f64>, String> {
    match typed(text) {
        None => Ok(None),
        Some(Ok(v)) if (lo..=hi).contains(&v) => Ok(Some(v)),
        _ => Err(format!("{what} needs a number from {lo} to {hi}")),
    }
}

fn pixels(text: &str, lo: f64, hi: f64, what: &str) -> Result<Option<f64>, String> {
    match in_range(text, lo, hi, what)? {
        Some(v) if v.fract() != 0.0 => Err(format!("{what} is a whole number of pixels")),
        v => Ok(v),
    }
}

impl ExportState {
    /// What is wrong with the values typed for this export, if anything. The limits are the
    /// commands' own.
    pub fn problem(&self, kind: ExportKind, doc: Option<DocKind>) -> Option<String> {
        let r = match kind {
            ExportKind::Mesh => {
                let colour = self.colour.trim();
                let good = colour.len() == 7
                    && colour.starts_with('#')
                    && colour[1..].chars().all(|c| c.is_ascii_hexdigit());
                in_range(&self.tolerance, 0.001, 5.0, "The tolerance").and_then(|_| {
                    if self.format == MeshFormat::ThreeMf && !colour.is_empty() && !good {
                        Err("The colour is written #rrggbb, as #ff8800".to_owned())
                    } else {
                        Ok(())
                    }
                })
            }
            ExportKind::Step => Ok(()),
            ExportKind::Picture if doc == Some(DocKind::Drawing) => {
                if self.by_width {
                    pixels(&self.width, 100.0, 10_000.0, "The width").map(|_| ())
                } else {
                    in_range(&self.dpi, 25.0, 1200.0, "The resolution").map(|_| ())
                }
            }
            ExportKind::Picture => pixels(&self.width, 1.0, 2048.0, "The width")
                .and_then(|_| pixels(&self.height, 1.0, 2048.0, "The height"))
                .map(|_| ()),
        };
        r.err()
    }
}

/// A labelled row with a short box, in the form grid of the window.
fn number_row(
    ui: &mut egui::Ui,
    label: &str,
    text: &mut String,
    name: &'static str,
    tip: (&str, &str),
) {
    ui.label(label);
    let r =
        crate::theme::paint::field(ui, egui::TextEdit::singleline(text).desired_width(90.0), "");
    r.widget_info(move || WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    crate::tips::on(r, tip.0, tip.1, None);
    ui.end_row();
}

/// The line on the unit of a mesh file.
pub fn mesh_unit_note(format: MeshFormat, shown: LengthUnit) -> String {
    let base = match format {
        MeshFormat::ThreeMf => "3MF says its unit in the file: millimetres.",
        _ => {
            "STL has no unit: the numbers are millimetres, and the program that reads it must take them so."
        }
    };
    if shown == LengthUnit::Inch {
        format!("{base} (This document shows inches; the file is in millimetres all the same.)")
    } else {
        base.to_owned()
    }
}

/// The line on the unit of a STEP file: the document's.
pub fn step_unit_note(unit: LengthUnit) -> String {
    format!(
        "Unit: {} (the document's unit; the file says it, and other programs convert).",
        unit.name().to_lowercase()
    )
}

/// How far from the surface a quality lets the triangles stray, for the window.
pub fn quality_words(q: Quality) -> &'static str {
    match q {
        Quality::Coarse => "within 0.1 mm of the surface, small file",
        Quality::Normal => "within 0.025 mm of the surface",
        Quality::Fine => "within 0.005 mm of the surface, large file",
    }
}

/// The other limit on the triangles, the same at every quality (the kernel's mesher).
pub const ANGLE_NOTE: &str = "At every quality neighbouring facets also differ by no more than 8 degrees, so small round details look the same in all three.";

fn file_name(r: &Value) -> String {
    let p = r["path"].as_str().unwrap_or("the file");
    std::path::Path::new(p)
        .file_name()
        .map_or_else(|| p.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// A count with thin groups of three: 12 345.
fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// What the status line says after an export of this window: the file's name and what is in it.
pub fn written(name: &str, r: &Value) -> String {
    let file = file_name(r);
    match name {
        "part.export_mesh" => {
            let triangles = grouped(r["triangles"].as_u64().unwrap_or(0));
            let quality = r["quality"].as_str().unwrap_or("normal");
            if r["watertight"] == json!(true) {
                format!(
                    "Wrote {file}: {triangles} triangles, closed (watertight), {quality} quality, millimetres"
                )
            } else {
                format!(
                    "Wrote {file}: {triangles} triangles. Warning: the mesh is not closed ({} open edges, {} bad edges), check the part before printing",
                    r["open_edges"].as_u64().unwrap_or(0),
                    r["bad_edges"].as_u64().unwrap_or(0)
                )
            }
        }
        "assembly.export_step" => {
            let products = r["products"].as_u64().unwrap_or(0);
            let instances = r["instances"].as_u64().unwrap_or(0);
            let unit = r["units"].as_str().unwrap_or("mm");
            let mut s = format!(
                "Wrote {file}: STEP assembly, {products} part(s) in {instances} placement(s), {unit}"
            );
            let left = r["left_out"].as_array().map_or(0, Vec::len);
            if left > 0 {
                s.push_str(&format!("; {left} component(s) without a solid left out"));
            }
            s
        }
        _ => {
            let bodies = r["bodies"].as_u64().unwrap_or(1);
            let unit = r["units"].as_str().unwrap_or("mm");
            format!("Wrote {file}: {bodies} body(ies) with names and colours, {unit}")
        }
    }
}

impl Shell {
    /// The kind and unit of the document in front.
    fn export_doc(&self) -> (Option<DocKind>, LengthUnit) {
        if self.home {
            return (None, LengthUnit::Mm);
        }
        self.docs
            .get(self.active)
            .map_or((None, LengthUnit::Mm), |d| (d.session_kind, d.units))
    }

    /// Open the export window for this, or say why it cannot be used now.
    pub fn open_export(&mut self, kind: ExportKind) {
        let (doc, _) = self.export_doc();
        let (title, why) = match kind {
            ExportKind::Mesh => (
                "Export STL",
                (doc != Some(DocKind::Part)).then_some("it works on a part"),
            ),
            ExportKind::Picture => ("Export PNG", None),
            ExportKind::Step => (
                "Export STEP",
                (!matches!(doc, Some(DocKind::Part | DocKind::Assembly)))
                    .then_some("it works on a part or an assembly"),
            ),
        };
        let (title, why) = match kind {
            ExportKind::Picture => (
                "Export PNG",
                (!matches!(doc, Some(DocKind::Part | DocKind::Drawing)))
                    .then_some("it works on a part or a drawing"),
            ),
            _ => (title, why),
        };
        let why = if self.live.is_none() {
            Some("there is no session here (these documents are only to look at)")
        } else {
            why
        };
        if let Some(why) = why {
            self.status = format!("{title}: {why}");
            return;
        }
        self.picking = None;
        self.export.open = Some(kind);
    }

    /// The choices of the window, into the arguments of the command a picked file makes.
    pub fn export_args(&self, purpose: Purpose, args: &mut Value) {
        match purpose {
            Purpose::PartStl | Purpose::Part3mf => {
                let format = if purpose == Purpose::Part3mf {
                    "3mf"
                } else {
                    "stl"
                };
                args["format"] = json!(format);
                args["ascii"] =
                    json!(purpose == Purpose::PartStl && self.export.format == MeshFormat::StlText);
                match typed(&self.export.tolerance) {
                    Some(Ok(t)) => args["tolerance"] = json!(t),
                    _ => args["quality"] = json!(self.export.quality.key()),
                }
                if purpose == Purpose::Part3mf {
                    if let Some((unit, _)) = UNITS_3MF.get(self.export.unit).filter(|u| u.0 != "mm")
                    {
                        args["units"] = json!(unit);
                    }
                    let colour = self.export.colour.trim();
                    if !colour.is_empty() {
                        args["colour"] = json!(colour);
                    }
                }
            }
            Purpose::ExportPng => {
                for (key, text) in [
                    ("width", &self.export.width),
                    ("height", &self.export.height),
                ] {
                    if let Some(Ok(v)) = typed(text) {
                        args[key] = json!(v as u32);
                    }
                }
            }
            Purpose::DrawingPng => {
                if self.export.by_width {
                    if let Some(Ok(v)) = typed(&self.export.width) {
                        args["width"] = json!(v as u32);
                    }
                } else if let Some(Ok(v)) = typed(&self.export.dpi) {
                    args["dpi"] = json!(v);
                }
            }
            Purpose::ExportStep => {
                let (_, unit) = self.export_doc();
                args["units"] = json!(unit.key());
            }
            _ => {}
        }
    }

    /// The window, while it is open.
    pub fn export_ui(&mut self, ctx: &egui::Context) {
        let Some(kind) = self.export.open else {
            return;
        };
        let (doc, unit) = self.export_doc();
        let (title, purpose_line) = match kind {
            ExportKind::Mesh => (
                "Export STL",
                "Write the part's solids as triangles, for printing or another program.",
            ),
            ExportKind::Step => (
                "Export STEP",
                "Write the solids as a STEP file, which most design programs read.",
            ),
            ExportKind::Picture if doc == Some(DocKind::Drawing) => {
                ("Export PNG", "Write the sheet in front as a picture.")
            }
            ExportKind::Picture => ("Export PNG", "Write a picture of the part."),
        };
        let id = egui::Id::new(WINDOW);
        let win = self.centred_fitting(ctx, egui::Window::new(title).resizable(false), id);
        let head = crate::dialogshell::Head::new(title)
            .purpose(Some(purpose_line))
            .closable();
        let mut s = self.export.clone();
        let mut format = s.format;
        let mut quality = s.quality;
        let mut choose = false;
        let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let shown = crate::dialogshell::show(ctx, id, win, &head, |ui| {
            ui.set_max_width(460.0);
            match kind {
                ExportKind::Mesh => {
                    crate::dialogshell::form(ui, "export-mesh-form", |ui| {
                        ui.label("Format");
                        let c = egui::ComboBox::from_id_salt("export-format")
                            .selected_text(format.name())
                            .show_ui(ui, |ui| {
                                for f in MeshFormat::ALL {
                                    if ui.selectable_label(format == f, f.name()).clicked() {
                                        format = f;
                                    }
                                }
                            })
                            .response;
                        c.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Format"));
                        crate::tips::on(c, TIP_KEYS[0], "Format", None);
                        ui.end_row();
                        ui.label("Quality");
                        ui.horizontal(|ui| {
                            for q in Quality::ALL {
                                let r = ui.selectable_label(quality == q, q.name());
                                r.widget_info(|| {
                                    WidgetInfo::selected(
                                        WidgetType::RadioButton,
                                        true,
                                        quality == q,
                                        format!("Quality {}", q.name()),
                                    )
                                });
                                if crate::tips::on(r, TIP_KEYS[1], q.name(), None).clicked() {
                                    quality = q;
                                }
                            }
                        });
                        ui.end_row();
                        number_row(
                            ui,
                            "Tolerance (mm)",
                            &mut s.tolerance,
                            "Mesh tolerance",
                            (TIP_KEYS[3], "Tolerance"),
                        );
                        if format == MeshFormat::ThreeMf {
                            ui.label("3MF unit");
                            let c = egui::ComboBox::from_id_salt("export-unit")
                                .selected_text(UNITS_3MF[s.unit.min(5)].1)
                                .show_ui(ui, |ui| {
                                    for (i, (_, name)) in UNITS_3MF.iter().enumerate() {
                                        if ui.selectable_label(s.unit == i, *name).clicked() {
                                            s.unit = i;
                                        }
                                    }
                                })
                                .response;
                            c.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::ComboBox, true, "3MF unit")
                            });
                            crate::tips::on(c, TIP_KEYS[4], "3MF unit", None);
                            ui.end_row();
                            number_row(
                                ui,
                                "Colour (#rrggbb)",
                                &mut s.colour,
                                "3MF colour",
                                (TIP_KEYS[5], "Colour"),
                            );
                        }
                    });
                    ui.label(RichText::new(quality_words(quality)).weak());
                    ui.label(RichText::new(ANGLE_NOTE).weak());
                    ui.add_space(4.0);
                    ui.label(mesh_unit_note(format, unit));
                    ui.label(
                        RichText::new("Each body is checked closed; the status line says the triangle count and whether the mesh is watertight.")
                            .weak(),
                    );
                }
                ExportKind::Step => {
                    if doc == Some(DocKind::Assembly) {
                        ui.label(ASSEMBLY_NOTE);
                        ui.label(
                            RichText::new("Hidden and suppressed components are left out; a mirrored one is written as a mirrored copy.")
                                .weak(),
                        );
                    } else {
                        ui.label("The part keeps its name, and each body its own name and colour.");
                        ui.label(RichText::new(FACE_COLOUR_NOTE).weak());
                    }
                    ui.add_space(4.0);
                    ui.label(step_unit_note(unit));
                }
                ExportKind::Picture if doc == Some(DocKind::Drawing) => {
                    ui.horizontal(|ui| {
                        ui.label("Size by");
                        let mut by = usize::from(s.by_width);
                        let options = [
                            (0, "Resolution", "Size by resolution"),
                            (1, "Width", "Size by width"),
                        ];
                        for r in crate::theme::paint::segmented(ui, &mut by, &options) {
                            crate::tips::on(r, TIP_KEYS[6], "Size by", None);
                        }
                        s.by_width = by == 1;
                    });
                    crate::dialogshell::form(ui, "export-png-form", |ui| {
                        if s.by_width {
                            number_row(
                                ui,
                                "Width (pixels)",
                                &mut s.width,
                                "Picture width",
                                (TIP_KEYS[8], "Width"),
                            );
                        } else {
                            number_row(
                                ui,
                                "Dots per inch",
                                &mut s.dpi,
                                "Picture dots per inch",
                                (TIP_KEYS[7], "Dots per inch"),
                            );
                        }
                    });
                    ui.label(RichText::new("Blank: 150 dots per inch.").weak());
                }
                ExportKind::Picture => {
                    crate::dialogshell::form(ui, "export-png-form", |ui| {
                        number_row(
                            ui,
                            "Width (pixels)",
                            &mut s.width,
                            "Picture width",
                            (TIP_KEYS[8], "Width"),
                        );
                        number_row(
                            ui,
                            "Height (pixels)",
                            &mut s.height,
                            "Picture height",
                            (TIP_KEYS[9], "Height"),
                        );
                    });
                    ui.label(RichText::new("Blank: 800 by 600 pixels; at most 2048.").weak());
                }
            }
            s.format = format;
            let problem = s.problem(kind, doc);
            if let Some(why) = &problem {
                ui.colored_label(crate::theme::tokens_of(ui).danger, why);
            }
            crate::dialogshell::footer(ui, Some(crate::dialogshell::ESC_HINT), |ui| {
                let can = problem.is_none();
                let ok = crate::dialogshell::primary_button(ui, "Choose file...", can);
                ok.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, can, format!("{title}: choose file"))
                });
                choose |= crate::tips::on(ok, TIP_KEYS[2], "Choose file...", problem.as_deref())
                    .clicked();
                let c = crate::dialogshell::secondary_button(ui, "Cancel", true);
                c.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, format!("{title}: cancel"))
                });
                cancel |= crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked();
            });
        });
        s.format = format;
        s.quality = quality;
        s.open = self.export.open;
        self.export = s;
        if cancel || shown.closed {
            self.export.open = None;
            return;
        }
        if choose {
            self.export.open = None;
            let purpose = match kind {
                ExportKind::Mesh => format.purpose(),
                ExportKind::Step => Purpose::ExportStep,
                ExportKind::Picture if doc == Some(DocKind::Drawing) => Purpose::DrawingPng,
                ExportKind::Picture => Purpose::ExportPng,
            };
            self.ask_file(purpose);
        }
    }
}

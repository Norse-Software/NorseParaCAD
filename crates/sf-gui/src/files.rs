//! Choosing files: what the ribbon's file buttons ask for, and the command each makes of the
//! file picked. The dialog is the program's own (`filebrowser`: drawn in the window, so it looks
//! the same everywhere and a test can reach it), and it asks the person where, never an agent.

use std::path::{Path, PathBuf};

use eframe::egui;
use serde_json::{Value, json};

use crate::filebrowser::{FileBrowser, Mode, View};

/// What a file is being chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Open,
    SaveAs,
    /// A copy of the document in a file of its own (the document stays where it is).
    SaveCopy,
    /// The file to use instead of a referenced one (the References window asked).
    ReplaceReference,
    /// A STEP, IGES or BREP file to bring in as a body, or an STL, 3MF or OBJ as a reference mesh
    /// (the Import Mesh dialog takes it).
    Import,
    ExportStep,
    ExportPng,
    ExportPdf,
    ExportSvg,
    ExportDxf,
    /// A part (or assembly) to place in an assembly.
    Place,
    /// A DXF drawing to read into the open sketch (the Import DXF window takes it).
    SketchDxf,
    /// A PNG or JPEG picture to put under the open sketch (the Image window takes it).
    SketchImage,
    /// A part or assembly for a field of a window to hold (no command takes it).
    Model,
    /// A PNG or JPEG image to keep in the part as a texture (the Appearance window takes it).
    Texture,
    /// The flat pattern of a sheet-metal part, as a DXF for cutting.
    ExportFlat,
    /// The picture the Render window shows, as a PNG.
    ExportRender,
    /// A sound file to mix into a film.
    ChooseSound,
    /// The film file the Render window makes.
    ExportFilm,
    /// The shape of a sculpt as a mesh file, for printing or another program.
    ExportStl,
    Export3mf,
    ExportObj,
    ExportGlb,
    /// The report of the stress check: a text file, and a PNG of the same name beside it.
    ExportReport,
    /// The report of the Frequencies or the Tolerance Stack window: a text file (wave 6).
    ExportAnalysis,
    /// The build plate of the Print tab as a 3MF for a slicer (`print.export`).
    ExportPrint,
    /// The solids of a part as an STL mesh, from the File tab (`part.export_mesh`).
    PartStl,
    /// The solids of a part as a 3MF mesh, from the File tab (`part.export_mesh`).
    Part3mf,
    /// A drawing sheet as a PNG picture (`drawing.export_png`).
    DrawingPng,
}

impl Purpose {
    pub fn title(self) -> &'static str {
        match self {
            Purpose::Open => "Open",
            Purpose::SaveAs => "Save as",
            Purpose::SaveCopy => "Save a copy",
            Purpose::ReplaceReference => "Choose the file to use instead",
            Purpose::Import => "Import",
            Purpose::ExportStep => "Export STEP",
            Purpose::ExportPng | Purpose::DrawingPng => "Export PNG",
            Purpose::ExportPdf => "Export PDF",
            Purpose::ExportSvg => "Export SVG",
            Purpose::ExportDxf => "Export DXF",
            Purpose::Place => "Place component",
            Purpose::SketchDxf => "Import DXF into the sketch",
            Purpose::SketchImage => "Choose a picture for the sketch",
            Purpose::Model => "Choose a part or assembly",
            Purpose::Texture => "Import an image",
            Purpose::ExportFlat => "Save flat pattern",
            Purpose::ExportRender => "Save picture",
            Purpose::ChooseSound => "Choose a sound file",
            Purpose::ExportFilm => "Save film",
            Purpose::ExportStl => "Export STL",
            Purpose::Export3mf => "Export 3MF",
            Purpose::ExportObj => "Export OBJ",
            Purpose::ExportGlb => "Export GLB",
            Purpose::ExportReport => "Save stress report",
            Purpose::ExportAnalysis => "Save analysis report",
            Purpose::ExportPrint => "Export 3MF for printing",
            Purpose::PartStl => "Export STL",
            Purpose::Part3mf => "Export 3MF",
        }
    }

    pub fn saves(self) -> bool {
        !matches!(
            self,
            Purpose::Open
                | Purpose::Import
                | Purpose::Place
                | Purpose::Model
                | Purpose::Texture
                | Purpose::SketchDxf
                | Purpose::SketchImage
                | Purpose::ChooseSound
                | Purpose::ReplaceReference
        )
    }

    /// What the files of its filter are called in the dialog.
    pub fn filter_name(self) -> &'static str {
        match self {
            Purpose::Open | Purpose::Place | Purpose::Model => "Norse ParaCAD files",
            Purpose::SaveAs | Purpose::SaveCopy => "Norse ParaCAD documents",
            Purpose::ReplaceReference => "Models and tables",
            Purpose::Import => "Models and meshes",
            Purpose::ExportStep => "STEP models",
            Purpose::ExportPng | Purpose::ExportRender | Purpose::DrawingPng => "PNG pictures",
            Purpose::Texture | Purpose::SketchImage => "Pictures",
            Purpose::ChooseSound => "Sound files",
            Purpose::ExportFilm => "Films",
            Purpose::ExportPdf => "PDF documents",
            Purpose::ExportSvg => "SVG drawings",
            Purpose::ExportDxf | Purpose::ExportFlat | Purpose::SketchDxf => "DXF drawings",
            Purpose::ExportStl | Purpose::PartStl => "STL meshes",
            Purpose::Export3mf | Purpose::ExportPrint | Purpose::Part3mf => "3MF files",
            Purpose::ExportObj => "OBJ meshes",
            Purpose::ExportGlb => "GLB models",
            Purpose::ExportReport | Purpose::ExportAnalysis => "Text files",
        }
    }

    /// The extensions that belong to it, the first one the one written.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Purpose::Open => &["sforge", "pdat", "adat", "cdat", "ddat"],
            Purpose::SaveAs | Purpose::SaveCopy => &["sforge"],
            Purpose::ReplaceReference => &[
                "sforge", "step", "stp", "iges", "igs", "brep", "sfparams", "csv",
            ],
            Purpose::Import => &["step", "stp", "iges", "igs", "brep", "stl", "3mf", "obj"],
            Purpose::ExportStep => &["step", "stp"],
            Purpose::ExportPng | Purpose::ExportRender | Purpose::DrawingPng => &["png"],
            Purpose::ChooseSound => &["wav", "flac", "mp3", "aac", "m4a", "ogg", "opus"],
            Purpose::ExportFilm => &["mp4", "webm", "mkv", "mov", "gif"],
            Purpose::ExportPdf => &["pdf"],
            Purpose::ExportSvg => &["svg"],
            Purpose::ExportDxf | Purpose::ExportFlat | Purpose::SketchDxf => &["dxf"],
            Purpose::ExportStl | Purpose::PartStl => &["stl"],
            Purpose::Export3mf | Purpose::ExportPrint | Purpose::Part3mf => &["3mf"],
            Purpose::ExportObj => &["obj"],
            Purpose::ExportGlb => &["glb"],
            Purpose::ExportReport | Purpose::ExportAnalysis => &["txt"],
            Purpose::Place | Purpose::Model => &["sforge", "pdat", "adat"],
            Purpose::Texture | Purpose::SketchImage => &["png", "jpg", "jpeg"],
        }
    }

    /// The command that takes the file, and its arguments.
    pub fn command(self, doc: Option<&str>, path: &Path) -> (&'static str, Value) {
        let p = path.display().to_string();
        let mut args = match self {
            Purpose::Open | Purpose::Import => json!({"path": p}),
            _ => json!({"path": p}),
        };
        if let Some(d) = doc
            && self != Purpose::Open
        {
            args["doc"] = json!(d);
        }
        let name = match self {
            Purpose::Open => "document.open",
            Purpose::SaveAs => "document.save",
            Purpose::SaveCopy => "document.save_copy",
            Purpose::Import => "feature.add_import",
            Purpose::ExportStep => "part.export_step",
            Purpose::ExportPng => "view.save_image",
            Purpose::DrawingPng => "drawing.export_png",
            Purpose::ExportPdf => "drawing.export_pdf",
            Purpose::ExportSvg => "drawing.export_svg",
            Purpose::ExportDxf => "drawing.export_dxf",
            Purpose::Place => "assembly.place",
            Purpose::ExportFlat => "sheetmetal.export_dxf",
            Purpose::ExportPrint => "print.export",
            Purpose::PartStl | Purpose::Part3mf => "part.export_mesh",
            Purpose::ExportStl | Purpose::Export3mf | Purpose::ExportObj | Purpose::ExportGlb => {
                "sculpt.mesh"
            }
            Purpose::Model
            | Purpose::Texture
            | Purpose::SketchDxf
            | Purpose::SketchImage
            | Purpose::ExportRender
            | Purpose::ChooseSound
            | Purpose::ExportFilm
            | Purpose::ReplaceReference
            | Purpose::ExportReport
            | Purpose::ExportAnalysis => "",
        };
        (name, args)
    }
}

/// An open file dialog and what it is for.
pub struct Picking {
    pub purpose: Purpose,
    pub browser: FileBrowser,
}

impl Picking {
    /// Start in `folder` (the one last used, or the person's own), with `name` ready in a save,
    /// in the grid or the list (`view`, as the dialog was last left). It opens in the middle of
    /// `area` (the view), about 60 per cent of the `window` in size.
    pub fn new(
        purpose: Purpose,
        folder: Option<PathBuf>,
        name: &str,
        window: egui::Rect,
        area: egui::Rect,
        view: View,
    ) -> Picking {
        let size = crate::dialogplace::file_dialog_size(window);
        let mode = if purpose.saves() {
            Mode::Save
        } else {
            Mode::Open
        };
        let browser = FileBrowser::new(
            mode,
            purpose.title(),
            purpose.filter_name(),
            purpose.extensions(),
            folder,
            name,
            view,
        )
        .placed(
            crate::dialogplace::centred_in(area, size),
            size,
            egui::vec2(520.0_f32.min(size.x), 380.0_f32.min(size.y)),
        );
        Picking { purpose, browser }
    }
}

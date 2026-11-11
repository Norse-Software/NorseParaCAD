//! Choosing files: what the ribbon's file buttons ask for, and the command each makes of the
//! file picked. The dialog is egui's own (drawn in the window, so it looks the same everywhere
//! and a test can reach it), and it asks the person where, never an agent.

use std::path::{Path, PathBuf};

use eframe::egui;
use egui_file_dialog::FileDialog;
use serde_json::{Value, json};

/// What a file is being chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Open,
    SaveAs,
    /// A copy of the document in a file of its own (the document stays where it is).
    SaveCopy,
    /// The file to use instead of a referenced one (the References window asked).
    ReplaceReference,
    /// A STEP, IGES or BREP file to bring in as a body.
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
    /// The build plate of the Print tab as a 3MF for a slicer (`print.export`).
    ExportPrint,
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
            Purpose::ExportPng => "Export PNG",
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
            Purpose::ExportPrint => "Export 3MF for printing",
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

    /// The extensions that belong to it, the first one the one written.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Purpose::Open => &["sforge", "pdat", "adat", "cdat", "ddat"],
            Purpose::SaveAs | Purpose::SaveCopy => &["sforge"],
            Purpose::ReplaceReference => &[
                "sforge", "step", "stp", "iges", "igs", "brep", "sfparams", "csv",
            ],
            Purpose::Import => &["step", "stp", "iges", "igs", "brep"],
            Purpose::ExportStep => &["step", "stp"],
            Purpose::ExportPng | Purpose::ExportRender => &["png"],
            Purpose::ChooseSound => &["wav", "flac", "mp3", "aac", "m4a", "ogg", "opus"],
            Purpose::ExportFilm => &["mp4", "webm", "mkv", "mov", "gif"],
            Purpose::ExportPdf => &["pdf"],
            Purpose::ExportSvg => &["svg"],
            Purpose::ExportDxf | Purpose::ExportFlat | Purpose::SketchDxf => &["dxf"],
            Purpose::ExportStl => &["stl"],
            Purpose::Export3mf | Purpose::ExportPrint => &["3mf"],
            Purpose::ExportObj => &["obj"],
            Purpose::ExportGlb => &["glb"],
            Purpose::ExportReport => &["txt"],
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
            Purpose::ExportPdf => "drawing.export_pdf",
            Purpose::ExportSvg => "drawing.export_svg",
            Purpose::ExportDxf => "drawing.export_dxf",
            Purpose::Place => "assembly.place",
            Purpose::ExportFlat => "sheetmetal.export_dxf",
            Purpose::ExportPrint => "print.export",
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
            | Purpose::ExportReport => "",
        };
        (name, args)
    }
}

/// An open file dialog and what it is for.
pub struct Picking {
    pub purpose: Purpose,
    pub dialog: FileDialog,
}

impl Picking {
    /// Start in `folder` (the one last used, or the person's own), with `name` ready in a save.
    /// It opens in the middle of `area` (the view), about 60 per cent of the `window` in size.
    pub fn new(
        purpose: Purpose,
        folder: Option<PathBuf>,
        name: &str,
        window: egui::Rect,
        area: egui::Rect,
    ) -> Picking {
        let exts = purpose.extensions();
        let size = crate::dialogplace::file_dialog_size(window);
        let mut dialog = FileDialog::new()
            .labels(labels())
            .title(purpose.title())
            .default_size(size)
            .min_size(egui::vec2(520.0_f32.min(size.x), 380.0_f32.min(size.y)))
            .max_size(window.size())
            .default_pos(crate::dialogplace::centred_in(area, size));
        if let Some(f) = folder.filter(|f| f.is_dir()) {
            dialog = dialog.initial_directory(f);
        }
        dialog = dialog
            .add_file_filter_extensions("Files of this kind", exts.to_vec())
            .default_file_filter("Files of this kind");
        if purpose.saves() {
            dialog = dialog
                .default_file_name(name)
                .add_save_extension("Files of this kind", exts[0])
                .default_save_extension("Files of this kind");
        }
        let mut p = Picking { purpose, dialog };
        if purpose.saves() {
            p.dialog.save_file();
        } else {
            p.dialog.pick_file();
        }
        p
    }
}

/// The dialog's words: in the language in use, and plain words (no pictograms in front, which a
/// screen reader would read out as the name of a drawing).
fn labels() -> egui_file_dialog::FileDialogLabels {
    egui_file_dialog::FileDialogLabels {
        title_select_file: "Open".to_owned(),
        title_save_file: "Save as".to_owned(),
        cancel: "Cancel".to_owned(),
        cancel_button: "Cancel".to_owned(),
        open_button: "Open".to_owned(),
        save_button: "Save".to_owned(),
        file_name: "File name".to_owned(),
        home_dir: "Home".to_owned(),
        desktop_dir: "Desktop".to_owned(),
        documents_dir: "Documents".to_owned(),
        downloads_dir: "Downloads".to_owned(),
        audio_dir: "Audio".to_owned(),
        pictures_dir: "Pictures".to_owned(),
        videos_dir: "Videos".to_owned(),
        heading_places: "Places".to_owned(),
        heading_devices: "Devices".to_owned(),
        heading_pinned: "Pinned".to_owned(),
        reload: "Reload".to_owned(),
        show_hidden: "Show hidden".to_owned(),
        ..Default::default()
    }
}

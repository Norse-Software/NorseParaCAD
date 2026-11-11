//! Making, opening, saving and closing documents, and bringing files in and out: the small windows
//! these ask the person with (what kind to make, which file, replace it, save before closing, allow
//! the rules of a file), and the commands they end in.

use std::path::PathBuf;

use eframe::egui;
use serde_json::{Value, json};
use sf_core::model::DocKind;

use crate::files::{Picking, Purpose};
use crate::shell::Shell;

/// The title of the file dialog that adds a part to a cutting sheet.
pub const CAM_ADD_TITLE: &str = "Add a part to the sheet";

impl Shell {
    /// Give a command to the session as the person, and remember it if it writes a file.
    fn send(&mut self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
        }
        if name == "document.save" {
            self.quit_save_sent();
        }
    }

    fn active_doc_id(&self) -> Option<String> {
        if self.home {
            return None;
        }
        self.docs.get(self.active).and_then(|d| d.id.clone())
    }

    fn active_kind(&self) -> Option<DocKind> {
        if self.home {
            return None;
        }
        self.docs.get(self.active).and_then(|d| d.session_kind)
    }

    /// Why a file command cannot be given now, or nothing.
    fn file_trouble(&self, purpose: Purpose) -> Option<&'static str> {
        if self.live.is_none() {
            return Some("there is no session here (these documents are only to look at)");
        }
        let kind = self.active_kind();
        match purpose {
            Purpose::Open => None,
            Purpose::SaveAs | Purpose::SaveCopy if kind.is_none() => Some("no document is open"),
            Purpose::SaveAs | Purpose::SaveCopy => None,
            Purpose::Import
            | Purpose::ExportStep
            | Purpose::ExportPng
            | Purpose::Texture
            | Purpose::ExportFlat
            | Purpose::ExportStl
            | Purpose::Export3mf
            | Purpose::ExportObj
            | Purpose::ExportGlb
            | Purpose::ExportReport
            | Purpose::ExportPrint
                if kind != Some(DocKind::Part) =>
            {
                Some("it works on a part")
            }
            Purpose::Place if !matches!(kind, Some(DocKind::Assembly | DocKind::Cam)) => {
                Some("it works on an assembly or a cutting sheet")
            }
            Purpose::ExportRender if !matches!(kind, Some(DocKind::Part | DocKind::Assembly)) => {
                Some("it works on a part or an assembly")
            }
            Purpose::ExportPdf | Purpose::ExportSvg if kind != Some(DocKind::Drawing) => {
                Some("it works on a drawing")
            }
            Purpose::ExportDxf if !matches!(kind, Some(DocKind::Drawing | DocKind::Cam)) => {
                Some("it works on a drawing or a cutting sheet")
            }
            _ => None,
        }
    }

    /// Ask the person for a file, for this.
    pub fn ask_file(&mut self, purpose: Purpose) {
        if let Some(why) = self.file_trouble(purpose) {
            self.status = format!("{}: {why}", purpose.title());
            return;
        }
        let folder = if purpose == Purpose::ExportReport {
            // the stress report starts by the document (or in a temporary Norse ParaCAD folder)
            Some(self.stress_report_folder())
        } else if let Some(dir) = (purpose == Purpose::ExportPrint)
            .then(|| self.docs.get(self.active).and_then(|d| d.path.clone()))
            .flatten()
            .and_then(|p| PathBuf::from(p).parent().map(std::path::Path::to_path_buf))
            .filter(|d| d.is_dir())
        {
            // the 3MF for printing starts in the folder of the saved document
            Some(dir)
        } else {
            self.last_folder
                .clone()
                .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        };
        let name = self
            .docs
            .get(self.active)
            .map(|d| d.title.trim_end_matches(".sforge").to_owned())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Untitled".into());
        let name = if purpose == Purpose::ExportReport {
            format!("{name}-stress-report.txt")
        } else {
            format!("{name}.{}", purpose.extensions()[0])
        };
        let window = if self.screen.is_finite() && self.screen.width() > 40.0 {
            self.screen
        } else {
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))
        };
        // in the view when it has the room, else in the central area (below the ribbon)
        let size = crate::dialogplace::file_dialog_size(window);
        let view = self.dialog_area();
        let area = if size.x <= view.width() && size.y <= view.height() {
            view
        } else if self.central.is_finite() && self.central.width() > 40.0 {
            self.central
        } else {
            window
        };
        let mut picking = Picking::new(purpose, folder, &name, window, area);
        if purpose == Purpose::Place && self.active_kind() == Some(DocKind::Cam) {
            // the same dialog as for an assembly, but a cutting sheet does not place components
            picking.dialog = std::mem::take(&mut picking.dialog).title(CAM_ADD_TITLE);
        }
        self.picking = Some(picking);
    }

    /// Save: to the file the document has, or ask where.
    pub fn save_active(&mut self) {
        if self.file_trouble(Purpose::SaveAs).is_some() {
            self.status = format!("{}: no document is open", "Save");
            return;
        }
        match self
            .docs
            .get(self.active)
            .map(|d| (d.path.is_some(), d.id.clone()))
        {
            Some((true, Some(id))) => {
                self.send("document.save", json!({"doc": id}));
                self.status = format!("{}...", "Save");
            }
            _ => self.ask_file(Purpose::SaveAs),
        }
    }

    /// Make a new document of a kind.
    pub fn new_document(&mut self, kind: DocKind) {
        let command = match kind {
            DocKind::Part => "part.new",
            DocKind::Assembly => "assembly.new",
            DocKind::Drawing => "drawing.new",
            DocKind::Cam => "cam.new",
        };
        self.send(command, json!({}));
        self.new_open = false;
    }

    /// Open a file by its path, as a click on one of the last used does.
    pub fn open_path(&mut self, path: &str) {
        // a file that is open already is shown, not opened a second time (its changes stay)
        let same = |a: &str, b: &str| {
            a == b
                || matches!(
                    (std::fs::canonicalize(a), std::fs::canonicalize(b)),
                    (Ok(x), Ok(y)) if x == y
                )
        };
        if let Some(i) = self
            .docs
            .iter()
            .position(|d| d.id.is_some() && d.path.as_deref().is_some_and(|p| same(p, path)))
        {
            self.show_document(i);
            self.status = format!("{} is open already", self.docs[i].title);
            return;
        }
        self.opening = Some(path.to_owned());
        self.file_cmd = Some(("document.open".into(), json!({"path": path})));
        self.send("document.open", json!({"path": path}));
        self.status = format!("{}...", "Open");
    }

    /// The command a picked file makes, and the answer it is waiting for.
    pub fn file_picked(&mut self, purpose: Purpose, path: PathBuf) {
        // a name without a folder is not left to the folder the program was started from
        let path = if path.is_absolute() || !purpose.saves() {
            path
        } else {
            self.export_path(&path.display().to_string())
        };
        self.last_folder = path.parent().map(PathBuf::from);
        if purpose == Purpose::Open {
            self.open_path(&path.display().to_string());
            return;
        }
        if purpose == Purpose::ReplaceReference {
            self.replace_picked(&path);
            return;
        }
        if purpose == Purpose::Model {
            if self.ops_file_picked(&path) {
                return;
            }
            // the file goes into the field of the window that asked for it
            if let (Some(d), Some(key)) = (self.dialog.as_mut(), self.browse_key.take()) {
                d.values.insert(key, json!(path.display().to_string()));
            }
            return;
        }
        if purpose == Purpose::SketchDxf {
            if let Some(e) = self.sketch.as_mut() {
                e.dxf_in.path = path.display().to_string();
            }
            return;
        }
        if purpose == Purpose::SketchImage {
            if let Some(e) = self.sketch.as_mut() {
                e.image.path = path.display().to_string();
                e.image.error.clear();
            }
            return;
        }
        if purpose == Purpose::Texture {
            self.appearance_texture_picked(path);
            return;
        }
        if purpose == Purpose::ExportRender {
            self.render_picked(&path);
            return;
        }
        if purpose == Purpose::ChooseSound {
            self.video_audio_picked(&path);
            return;
        }
        if purpose == Purpose::ExportFilm {
            self.video_output_picked(&path);
            return;
        }
        if purpose == Purpose::ExportReport {
            self.stress_report_picked(&path);
            return;
        }
        if let Some(format) = match purpose {
            Purpose::ExportStl => Some("stl"),
            Purpose::Export3mf => Some("3mf"),
            Purpose::ExportObj => Some("obj"),
            Purpose::ExportGlb => Some("glb"),
            _ => None,
        } {
            self.sculpt_export_picked(format, &path);
            return;
        }
        let doc = self.active_doc_id();
        let (name, mut args) = purpose.command(doc.as_deref(), &path);
        if purpose == Purpose::ExportPrint {
            self.print_plates_export_args(&mut args);
        }
        // the type of drawing or sheet picks the DXF command
        let name = if purpose == Purpose::ExportDxf && self.active_kind() == Some(DocKind::Cam) {
            "cam.export_dxf"
        } else if purpose == Purpose::Place && self.active_kind() == Some(DocKind::Cam) {
            // a part for a cutting sheet
            "cam.add_part"
        } else {
            name
        };
        self.file_cmd = Some((name.to_owned(), args.clone()));
        self.send(name, args);
        self.status = format!("{}...", purpose.title());
    }

    /// The file dialog, while one is open.
    pub fn files_ui(&mut self, ctx: &egui::Context) {
        let Some(p) = self.picking.as_mut() else {
            return;
        };
        let focus_before = ctx.memory(|m| m.focused());
        p.dialog.update(ctx);
        // A text box the dialog just put the cursor in by itself (the path bar, when it opens)
        // has its text selected, so that what is typed replaces the folder that stands there.
        let focus_now = ctx.memory(|m| m.focused());
        if let Some(id) = focus_now.filter(|id| Some(*id) != focus_before)
            && !ctx.input(|i| i.pointer.any_pressed())
            && let Some(mut state) = egui::TextEdit::load_state(ctx, id)
            && let Some(r) = state.cursor.char_range()
            && r.primary == r.secondary
            && r.primary.index.0 > 0
        {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    r.primary,
                )));
            state.store(ctx, id);
        }
        let purpose = p.purpose;
        if let Some(path) = p.dialog.take_picked() {
            self.picking = None;
            self.file_picked(purpose, path);
        } else if matches!(p.dialog.state(), egui_file_dialog::DialogState::Cancelled) {
            self.picking = None;
        }
    }

    /// What kind of document to make.
    pub fn new_ui(&mut self, ctx: &egui::Context) {
        if !self.new_open {
            return;
        }
        let mut open = true;
        self.centred(egui::Window::new("New"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                for (kind, label) in [
                    (DocKind::Part, "Part"),
                    (DocKind::Assembly, "Assembly"),
                    (DocKind::Drawing, "Drawing"),
                    (DocKind::Cam, "Cutting sheet"),
                ] {
                    let b = ui.add_enabled(
                        self.live.is_some(),
                        egui::Button::new(label).min_size(egui::vec2(180.0, 26.0)),
                    );
                    b.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            self.live.is_some(),
                            format!("New {}", label.to_lowercase()),
                        )
                    });
                    if b.clicked() {
                        self.new_document(kind);
                    }
                }
            });
        if !open {
            self.new_open = false;
        }
    }

    /// Replace a file that is there?
    pub fn replace_ui(&mut self, ctx: &egui::Context) {
        let Some((name, args)) = self.replace.clone() else {
            return;
        };
        let file = args["path"].as_str().unwrap_or("").to_owned();
        self.centred(egui::Window::new("Replace the file?"))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("{file} is there already."));
                ui.horizontal(|ui| {
                    if ui.button("Replace").clicked() {
                        let mut a = args.clone();
                        a["overwrite"] = json!(true);
                        self.file_cmd = None;
                        self.send(&name, a);
                        self.replace = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.replace = None;
                        self.file_cmd = None;
                    }
                });
            });
    }

    /// A document with changes that are not saved is being closed.
    pub fn confirm_close_ui(&mut self, ctx: &egui::Context) {
        let Some(id) = self.confirm_close.clone() else {
            return;
        };
        let title = self
            .docs
            .iter()
            .find(|d| d.id.as_deref() == Some(id.as_str()))
            .map_or_else(|| id.clone(), |d| d.title.clone());
        self.centred(egui::Window::new("Close without saving?"))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("{title} has changes that are not saved."));
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        if let Some(i) = self
                            .docs
                            .iter()
                            .position(|d| d.id.as_deref() == Some(id.as_str()))
                        {
                            self.show_document(i);
                            self.save_active();
                        }
                        self.confirm_close = None;
                    }
                    if ui.button("Discard").clicked() {
                        if let Some(i) = self
                            .docs
                            .iter()
                            .position(|d| d.id.as_deref() == Some(id.as_str()))
                        {
                            self.close_document(i, true);
                        }
                        self.confirm_close = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_close = None;
                    }
                });
            });
    }

    /// The rules of a file the person opened wait for them.
    pub fn trust_ui(&mut self, ctx: &egui::Context) {
        let Some(doc) = self.trust.clone() else {
            return;
        };
        egui::Window::new("This file has rules")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
            .show(ctx, |ui| {
                ui.label("Its rules are small programs. They do not run until you allow them.");
                ui.horizontal(|ui| {
                    if ui.button("Allow the rules").clicked()
                        && let Some(l) = &self.live
                    {
                        l.allow_scripts(&doc, false);
                    }
                    if ui.button("Not now").clicked() {
                        self.trust = None;
                    }
                });
            });
    }

    /// The windows above, in one call.
    pub fn document_windows(&mut self, ctx: &egui::Context) {
        self.files_ui(ctx);
        self.new_ui(ctx);
        self.replace_ui(ctx);
        self.confirm_close_ui(ctx);
        self.quit_ui(ctx);
        self.recover_ui(ctx);
        self.crash_ui(ctx);
        self.trust_ui(ctx);
    }
}

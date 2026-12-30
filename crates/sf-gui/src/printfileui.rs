//! The Print File window (File tab): whether an STL, 3MF or STEP file is written beside the
//! part or assembly at each save. The window reads and sets the choice with
//! `document.get_print_file` and `document.set_print_file`, as an agent does. Allowing a file
//! the program did not write to be replaced is the window's alone: no command does it.

use std::path::PathBuf;

use eframe::egui;
use serde_json::{Value, json};
use sf_io::printfile::PrintFile;

use crate::shell::Shell;

/// The label of the button in the File tab, and the title of the window.
pub const BUTTON: &str = "Print File";

/// The choices: what is stored, what the window says, and the tip.
pub const CHOICES: [(PrintFile, &str, &str); 4] = [
    (PrintFile::Off, "Off", "printfile:Off"),
    (PrintFile::Stl, "STL", "printfile:STL"),
    (PrintFile::ThreeMf, "3MF", "printfile:3MF"),
    (PrintFile::Step, "STEP", "printfile:STEP"),
];

/// What the window holds.
#[derive(Debug, Default)]
pub struct PrintFileUi {
    pub open: bool,
    pub doc: Option<String>,
    /// What the document holds; None until it has answered.
    pub stored: Option<PrintFile>,
    /// What is marked in the window.
    pub marked: Option<PrintFile>,
    /// The files beside the document that the program did not write, by format.
    pub in_the_way: Vec<(PrintFile, PathBuf)>,
    /// The person ticked that the marked format's file may be replaced.
    pub replace: bool,
    pub error: Option<String>,
}

impl Shell {
    /// Open the window for the part or assembly in front.
    pub fn printfile_open(&mut self) {
        let doc = self
            .docs
            .get(self.active)
            .filter(|d| {
                !self.home
                    && d.session
                    && matches!(
                        d.kind,
                        crate::docs::Kind::Part | crate::docs::Kind::Assembly
                    )
            })
            .and_then(|d| d.id.clone());
        if doc.is_none() || self.live.is_none() {
            self.status = format!("{BUTTON}: open a part or an assembly first.");
            return;
        }
        self.printfile = PrintFileUi {
            open: true,
            doc: doc.clone(),
            ..PrintFileUi::default()
        };
        if let Some(l) = &self.live {
            l.command("document.get_print_file", json!({"doc": doc}));
        }
    }

    /// The ribbon button. True when it was this one.
    pub fn printfile_button(&mut self, name: &str) -> bool {
        if name != BUTTON {
            return false;
        }
        self.printfile_open();
        true
    }

    /// The answer of `document.get_print_file`.
    pub(crate) fn printfile_answered(&mut self, result: &Value) {
        let w = &mut self.printfile;
        if result["ok"] == json!(true) {
            w.stored = serde_json::from_value(result["result"]["format"].clone()).ok();
            w.marked = w.stored;
            w.in_the_way = result["result"]["in_the_way"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| {
                    let format = serde_json::from_value(f["format"].clone()).ok()?;
                    Some((format, PathBuf::from(f["file"].as_str()?)))
                })
                .collect();
        } else {
            w.error = result["error"]["message"].as_str().map(str::to_owned);
        }
    }

    /// The window, when it is open.
    pub fn printfile_ui(&mut self, ctx: &egui::Context) {
        if !self.printfile.open {
            return;
        }
        let head = crate::dialogshell::Head::new(BUTTON)
            .purpose(crate::dialogshell::purpose_of(BUTTON))
            .closable();
        let mut ok = false;
        let mut cancel = false;
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new("print_file_on_save"),
            self.centred(egui::Window::new(BUTTON)).resizable(false),
            &head,
            |ui| {
                ui.set_max_width(420.0);
                let w = &mut self.printfile;
                for (format, label, key) in CHOICES {
                    let can = w.stored.is_some();
                    let r = ui
                        .add_enabled(can, egui::RadioButton::new(w.marked == Some(format), label));
                    if crate::tips::on(r, key, label, None).clicked() {
                        w.marked = Some(format);
                        // a tick is for one file
                        w.replace = false;
                    }
                }
                ui.add_space(crate::theme::space::SM);
                ui.label(
                    "At each save the file is written next to the document, with its name. A \
                     file of that name is replaced only if this program wrote it and nobody has \
                     changed it since.",
                );
                if let Some((_, file)) = w.in_the_way.iter().find(|(f, _)| Some(*f) == w.marked) {
                    let name = file
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    ui.colored_label(
                        crate::theme::tokens_of(ui).warning,
                        format!(
                            "{name} is there already and was not written by this program (or was \
                             changed since). It is left as it is unless you tick below."
                        ),
                    );
                    let r = crate::theme::paint::checkbox(
                        ui,
                        &mut w.replace,
                        format!("Replace {name}"),
                    );
                    crate::tips::on(r, "printfile:Replace", "Replace", None);
                }
                if let Some(e) = &w.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
                }
                let can = w.marked.is_some();
                let why = (!can).then_some("The document has not answered yet.");
                let answer = crate::dialogshell::ok_cancel(ui, can, why);
                ok = answer.ok;
                cancel = answer.cancel;
            },
        );
        if ok {
            let w = &self.printfile;
            if let Some(format) = w.marked
                && w.marked != w.stored
                && let Some(l) = &self.live
            {
                l.command(
                    "document.set_print_file",
                    json!({"doc": w.doc, "format": format.word()}),
                );
            }
            if w.replace
                && let Some((_, file)) = w.in_the_way.iter().find(|(f, _)| Some(*f) == w.marked)
                && let Some(l) = &self.live
            {
                let file = file.clone();
                let shown = file.display().to_string();
                let done = l
                    .host
                    .run(move |s, _| sf_io::printfile::allow_replacing(s, &file));
                self.status = match done {
                    Some(Ok(())) => format!("Print File: {shown} is replaced at the next save"),
                    Some(Err(e)) => format!("Print File: {shown} stays as it is: {e}"),
                    None => format!("Print File: {shown} stays as it is: the session has stopped"),
                };
            }
        }
        if ok
            || cancel
            || shown.closed
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.printfile.open = false;
        }
    }
}

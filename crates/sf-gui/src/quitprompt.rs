//! Leaving the program with documents that have changes: File > Exit, the quit key and the
//! window's own close button all come here. Each document with unsaved changes is asked about in
//! turn ("Save changes to <name>?": Save, Don't save, Cancel, and "Don't save any" while more than
//! one is left), the way closing one document's tab asks. Nothing is asked when nothing has
//! changed. Cancel, a save that fails and a Save as window closed without a file all keep the
//! program open with every document as it was.
//!
//! The answer to a save is read from the document itself: it is saved when the session says it
//! has no changes left (and a file). A save that is refused stops the leaving, except a refusal
//! because the file is there, which waits for the "Replace the file?" window.

use eframe::egui::{self, Key, Modifiers, WidgetInfo, WidgetType};

use crate::shell::Shell;

/// Where the leaving is.
#[derive(Clone, Debug, Default)]
pub struct Quitting {
    /// Documents answered for: saved, or "Don't save".
    pub done: Vec<String>,
    /// The document being saved before the program closes.
    pub saving: Option<String>,
    /// Whether the save command of `saving` has gone to the session (an untitled document first
    /// waits for the Save as window, a file that is there for the Replace window).
    pub sent: bool,
}

/// The accessibility names of the buttons (the visible words are Save, Don't save, Don't save
/// any and Cancel; these say what they do, as a screen reader hears them).
pub const SAVE: &str = "Save and then close";
pub const DONT_SAVE: &str = "Close without saving";
pub const DONT_SAVE_ANY: &str = "Close without saving any document";
pub const CANCEL: &str = "Keep the program open";

impl Shell {
    /// Documents with changes that are not saved and that have not been answered for yet.
    pub fn unsaved_documents(&self) -> Vec<usize> {
        let done = self
            .quitting
            .as_ref()
            .map(|q| q.done.as_slice())
            .unwrap_or(&[]);
        (0..self.docs.len())
            .filter(|&i| {
                let d = &self.docs[i];
                d.session && d.modified && d.id.as_ref().is_some_and(|id| !done.contains(id))
            })
            .collect()
    }

    /// The person asked to leave (File > Exit, the quit key, or the window's close button):
    /// leave at once when nothing is unsaved, else start asking. Asking again while the questions
    /// are up changes nothing.
    pub fn request_quit(&mut self) {
        if self.quitting.is_some() || self.quit {
            return;
        }
        if self.unsaved_documents().is_empty() {
            self.quit = true;
        } else {
            self.quitting = Some(Quitting::default());
        }
    }

    /// The window is asked to close (its close button, or the desktop): whether to hold the close
    /// back. It is held when a document has unsaved changes, and the questions start; a run that
    /// closes whatever is unsaved (`forced`: `--exit-after`) and a close the program asked for
    /// itself are let through.
    pub fn hold_window_close(&mut self, forced: bool) -> bool {
        if forced || self.quit {
            return false;
        }
        if self.quitting.is_none() && self.unsaved_documents().is_empty() {
            self.quit = true;
            return false;
        }
        self.request_quit();
        true
    }

    /// Give up leaving: everything stays open as it is.
    pub fn quit_cancelled(&mut self, why: &str) {
        if self.quitting.take().is_some() && !why.is_empty() {
            self.status = why.to_owned();
        }
    }

    /// A command the session answered while the program is leaving: a save that failed stops it.
    pub fn quit_answered(&mut self, name: &str, result: &serde_json::Value) {
        if name != "document.save" || result["ok"] == serde_json::json!(true) {
            return;
        }
        let Some(q) = self.quitting.as_mut() else {
            return;
        };
        if q.saving.is_none() {
            return;
        }
        if result["error"]["code"] == "file_exists" {
            // the "Replace the file?" window decides: Replace sends the save again
            q.sent = false;
        } else {
            self.quit_cancelled("");
        }
    }

    /// A save command went to the session (from Save, Save as or Replace).
    pub fn quit_save_sent(&mut self) {
        if let Some(q) = self.quitting.as_mut()
            && q.saving.is_some()
        {
            q.sent = true;
        }
    }

    /// The question for the next document with changes, or the wait for a save.
    pub fn quit_ui(&mut self, ctx: &egui::Context) {
        let Some(q) = self.quitting.clone() else {
            return;
        };
        if let Some(id) = &q.saving {
            match self.docs.iter().find(|d| d.id.as_ref() == Some(id)) {
                // closed some other way meanwhile: nothing to save
                None => self.quit_step_done(id),
                Some(d) if !d.modified && d.path.is_some() => self.quit_step_done(id),
                // the Save as or the Replace window is up: its answer is waited for
                Some(_) if self.picking.is_some() || self.replace.is_some() => {}
                // the save is on its way
                Some(_) if q.sent => {}
                Some(_) => self.quit_cancelled("Exit cancelled: the document was not saved"),
            }
            return;
        }
        let open = self.unsaved_documents();
        let Some(&i) = open.first() else {
            self.quitting = None;
            self.quit = true;
            return;
        };
        let id = self.docs[i].id.clone().unwrap_or_default();
        let title = self.docs[i].title.clone();
        let more = open.len() - 1;
        let (mut save, mut skip, mut skip_all, mut cancel) = (false, false, false, false);
        let head = crate::dialogshell::Head::new("Save changes?");
        crate::dialogshell::show(
            ctx,
            egui::Id::new("quit-save-changes"),
            self.centred(egui::Window::new("Save changes?"))
                .resizable(false),
            &head,
            |ui| {
                ui.label(format!("Save changes to {title}?"));
                if more > 0 {
                    let (s, are) = if more == 1 { ("", "is") } else { ("s", "are") };
                    ui.label(
                        egui::RichText::new(format!(
                            "{more} more document{s} with changes {are} open."
                        ))
                        .color(crate::theme::tokens_of(ui).text_muted),
                    );
                }
                // the primary at the right, then the others from the right
                crate::dialogshell::footer(ui, Some(crate::dialogshell::ESC_HINT), |ui| {
                    let button = |ui: &mut egui::Ui, text: &str, name: &str, key: &str, main| {
                        let b = if main {
                            crate::dialogshell::primary_button(ui, text, true)
                        } else {
                            crate::dialogshell::secondary_button(ui, text, true)
                        };
                        let name = name.to_owned();
                        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
                        crate::tips::on(b, key, text, None).clicked()
                    };
                    save = button(ui, "Save", SAVE, "quit:Save", true);
                    skip = button(ui, "Don't save", DONT_SAVE, "quit:Dont save", false);
                    if more > 0 {
                        skip_all = button(
                            ui,
                            "Don't save any",
                            DONT_SAVE_ANY,
                            "quit:Dont save any",
                            false,
                        );
                    }
                    cancel = button(ui, "Cancel", CANCEL, "quit:Cancel", false);
                });
            },
        );
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            cancel = true;
        }
        if cancel {
            self.quit_cancelled("Exit cancelled");
        } else if skip_all {
            let ids: Vec<String> = open
                .iter()
                .filter_map(|&j| self.docs[j].id.clone())
                .collect();
            if let Some(q) = self.quitting.as_mut() {
                q.done.extend(ids);
            }
        } else if skip {
            self.quit_step_done(&id);
        } else if save {
            if let Some(q) = self.quitting.as_mut() {
                q.saving = Some(id);
                q.sent = false;
            }
            self.show_document(i);
            self.save_active();
        }
    }

    /// One document is answered for (saved, or not to be saved).
    fn quit_step_done(&mut self, id: &str) {
        if let Some(q) = self.quitting.as_mut() {
            q.saving = None;
            q.sent = false;
            q.done.push(id.to_owned());
        }
    }
}

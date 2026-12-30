//! The Send to Slicer window of the Print tab: pick a slicer found on this computer
//! (`slicers.rs`) or any other program, write the plate as a 3MF (`print.export`, the same an
//! agent gives) and open the file in it. Starting a program is something only the person does
//! here: there is no command for it.

use std::path::PathBuf;

use eframe::egui::{self, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::filebrowser::{FileBrowser, Mode, Outcome, View};
use crate::shell::Shell;
use crate::slicers::{self, Choice, Slicer, SlicerEnv};

/// The label of the button in the Print tab, and the title of the window.
pub const BUTTON: &str = "Send to Slicer";

/// The tips of the window's own controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 4] = [
    "slicer:Choose",
    "slicer:Other",
    "slicer:Program",
    "slicer:Browse",
];

/// What the Send to Slicer window and its button hold.
#[derive(Default)]
pub struct SlicerUi {
    /// Where to look and write; a test puts its own here. None: this process's own.
    pub env: Option<SlicerEnv>,
    pub win: Option<SlicerWin>,
    /// A file asked for and not yet written.
    pub pending: Option<Pending>,
}

/// The open window.
pub struct SlicerWin {
    env: SlicerEnv,
    pub found: Vec<Slicer>,
    /// The found program chosen; None: the other program.
    pub selected: Option<usize>,
    /// The path of the other program, as typed.
    pub path: String,
    browse: Option<FileBrowser>,
    pub error: Option<String>,
}

/// The export that is under way for a slicer.
pub struct Pending {
    env: SlicerEnv,
    found: Vec<Slicer>,
    choice: Choice,
    name: String,
    file: PathBuf,
}

impl SlicerWin {
    fn choice(&self) -> Option<Choice> {
        match self.selected {
            Some(i) => self.found.get(i).map(|s| Choice::Found(s.id.clone())),
            None => {
                let text = self.path.trim();
                (!text.is_empty()).then(|| {
                    Choice::Program(crate::filebrowser::typed_path(
                        text,
                        crate::filebrowser::home_dir().as_deref(),
                    ))
                })
            }
        }
    }
}

impl Shell {
    /// Open the window for the part in front.
    pub fn slicer_open(&mut self) {
        if self.print_part().is_none() {
            self.status = format!("{BUTTON}: open a part first");
            return;
        }
        let env = self
            .slicer
            .env
            .clone()
            .unwrap_or_else(SlicerEnv::from_process);
        let found = slicers::find(&env);
        let mut selected = (!found.is_empty()).then_some(0);
        let mut path = String::new();
        match Choice::load(&env.config) {
            Some(Choice::Found(id)) => {
                selected = found.iter().position(|s| s.id == id).or(selected);
            }
            Some(Choice::Program(p)) => {
                selected = None;
                path = p.display().to_string();
            }
            None => {}
        }
        self.slicer.win = Some(SlicerWin {
            env,
            found,
            selected,
            path,
            browse: None,
            error: None,
        });
    }

    /// The name of the file the slicer gets: the document's, with the plate's number when there
    /// are several.
    fn slicer_file_name(&self, plate: Option<u32>) -> String {
        let name = self
            .docs
            .get(self.active)
            .map_or("part", |d| d.title.as_str());
        let stem = name
            .strip_suffix(".sforge")
            .unwrap_or(name)
            .replace('/', "_");
        match plate {
            Some(n) => format!("{stem}-plate{n}.3mf"),
            None => format!("{stem}.3mf"),
        }
    }

    /// OK was pressed: remember the choice and ask for the file.
    fn slicer_send(&mut self) {
        let Some(mut w) = self.slicer.win.take() else {
            return;
        };
        let Some(choice) = w.choice() else {
            self.slicer.win = Some(w);
            return;
        };
        let name = match &choice {
            Choice::Found(id) => w
                .found
                .iter()
                .find(|s| &s.id == id)
                .map_or_else(|| id.clone(), |s| s.name.clone()),
            Choice::Program(p) => {
                if !slicers::can_run(p) {
                    w.error = Some(format!(
                        "{} is not a program that can be started.",
                        p.display()
                    ));
                    self.slicer.win = Some(w);
                    return;
                }
                p.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            }
        };
        let plate = (self.print_plates().len() > 1).then(|| self.print_active_plate());
        let out = w.env.out_dir.clone();
        if let Err(e) = std::fs::create_dir_all(&out) {
            w.error = Some(format!("{} could not be made: {e}", out.display()));
            self.slicer.win = Some(w);
            return;
        }
        let file = out.join(self.slicer_file_name(plate));
        // a choice that cannot be written down is asked again next time, nothing more
        let _ = choice.save(&w.env.config);
        let mut args = json!({"path": file.to_string_lossy(), "overwrite": true});
        if let Some(n) = plate {
            args["plate"] = json!(n);
        }
        self.slicer.pending = Some(Pending {
            env: w.env,
            found: w.found,
            choice,
            name: name.clone(),
            file,
        });
        self.status = format!("Writing the file for {name}...");
        self.print_send("print.export", args);
    }

    /// The answer of `print.export`. `true`: it was the file for a slicer.
    pub(crate) fn slicer_answered(&mut self, result: &Value) -> bool {
        let Some(p) = &self.slicer.pending else {
            return false;
        };
        let ok = result["ok"] == json!(true);
        // (an export the person asked for in between is not ours)
        if ok
            && result["result"]["file"].as_str().map(std::path::Path::new) != Some(p.file.as_path())
        {
            return false;
        }
        let Some(p) = self.slicer.pending.take() else {
            return false;
        };
        self.status = if ok {
            match slicers::open(&p.env, &p.found, &p.choice, &p.file) {
                Ok(()) => format!("Sent to {}: {}", p.name, p.file.display()),
                Err(e) => format!("{e} The file is at {}.", p.file.display()),
            }
        } else {
            format!(
                "Nothing was sent to {}: {}",
                p.name,
                result["error"]["message"]
                    .as_str()
                    .unwrap_or("the file could not be written.")
            )
        };
        self.file_cmd = None;
        true
    }

    /// The window, when it is open.
    pub fn slicer_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.slicer.win.take() else {
            return;
        };
        if let Some(b) = &mut w.browse {
            match b.show(ctx) {
                Outcome::Open => {}
                Outcome::Chosen(p) => {
                    w.path = p.display().to_string();
                    w.selected = None;
                    w.browse = None;
                }
                Outcome::Cancelled => w.browse = None,
            }
            self.slicer.win = Some(w);
            return;
        }
        let head = crate::dialogshell::Head::new(BUTTON)
            .purpose(crate::dialogshell::purpose_of("print:Send to Slicer"))
            .closable();
        let mut send = false;
        let mut cancel = false;
        let mut browse = false;
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new("send_to_slicer"),
            self.centred(egui::Window::new(BUTTON)).resizable(false),
            &head,
            |ui| {
                ui.set_max_width(460.0);
                if w.found.is_empty() {
                    ui.label(
                        "No slicer was found: no installed program says it opens 3MF or STL \
                         files. Install one, or choose its program file below.",
                    );
                }
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| {
                        for (i, s) in w.found.iter().enumerate() {
                            let r = ui.radio(w.selected == Some(i), &s.name);
                            if crate::tips::on(r, "slicer:Choose", &s.name, None).clicked() {
                                w.selected = Some(i);
                            }
                        }
                    });
                let r = ui.radio(w.selected.is_none(), "Another program");
                if crate::tips::on(r, "slicer:Other", "Another program", None).clicked() {
                    w.selected = None;
                }
                ui.horizontal(|ui| {
                    let e = ui.add(
                        egui::TextEdit::singleline(&mut w.path)
                            .desired_width(330.0)
                            .hint_text("/path/to/the program"),
                    );
                    e.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Program file")
                    });
                    if e.changed() {
                        w.selected = None;
                        w.error = None;
                    }
                    crate::tips::on(e, "slicer:Program", "Program file", None);
                    let b = ui.button("Browse...");
                    browse = crate::tips::on(b, "slicer:Browse", "Browse...", None).clicked();
                });
                ui.add_space(crate::theme::space::SM);
                ui.label(
                    "The plate shown is written as a 3MF file and opened in the program, the \
                     way a double click on the file opens it.",
                );
                if let Some(e) = &w.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
                }
                let can = w.choice().is_some();
                let why = (!can).then_some("Choose a program first.");
                let answer = crate::dialogshell::ok_cancel(ui, can, why);
                send = answer.ok;
                cancel = answer.cancel;
            },
        );
        if shown.closed
            || cancel
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            return;
        }
        if browse {
            let size = crate::dialogplace::file_dialog_size(ctx.content_rect());
            w.browse = Some(
                FileBrowser::new(
                    Mode::Open,
                    "Choose the slicer program",
                    "AppImage programs",
                    &["AppImage"],
                    crate::filebrowser::home_dir(),
                    "",
                    View::List,
                )
                .placed(
                    crate::dialogplace::centred_in(ctx.content_rect(), size),
                    size,
                    egui::vec2(520.0_f32.min(size.x), 380.0_f32.min(size.y)),
                ),
            );
        }
        self.slicer.win = Some(w);
        if send {
            self.slicer_send();
        }
    }
}

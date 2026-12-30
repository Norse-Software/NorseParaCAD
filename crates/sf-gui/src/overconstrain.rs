//! A new driving dimension that would over-constrain the sketch (it repeats what the other
//! constraints hold, or fights them). Settings > Sketch says what happens (P2 error UX,
//! `docs/RESEARCH-ERROR-UX.md` section 4 item 10):
//!
//! * **Make it a reference** (the default, as before): it shows the size and does not drive it;
//! * **Ask**: nothing is added yet, and a small window asks: make it a reference, keep it
//!   driving (the constraints it repeats or fights are taken out; the status line names them),
//!   or cancel;
//! * **Keep it driving**: as the window's second choice, without asking.
//!
//! All of it is the session's `sketch.constrain` with `if_over` (`reference`, `replace`, `ask`),
//! so an agent can do the same.

use eframe::egui::{self, Align2, Context, RichText, vec2};
use serde_json::{Value, json};

use crate::messages::{Severity, TIP_KEYS};
use crate::shell::Shell;
use crate::theme::{self, space};

/// What a new driving dimension that would over-constrain the sketch becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IfOver {
    /// Ask each time.
    Ask,
    /// A reference dimension (the default).
    #[default]
    Reference,
    /// It drives; what it repeats or fights is taken out.
    Driving,
}

impl IfOver {
    pub const ALL: [IfOver; 3] = [IfOver::Ask, IfOver::Reference, IfOver::Driving];

    /// The word the settings file keeps.
    pub fn key(self) -> &'static str {
        match self {
            IfOver::Ask => "ask",
            IfOver::Reference => "reference",
            IfOver::Driving => "driving",
        }
    }

    pub fn from_key(k: &str) -> Option<IfOver> {
        IfOver::ALL.into_iter().find(|c| c.key() == k)
    }

    /// What Settings > Sketch calls it.
    pub fn label(self) -> &'static str {
        match self {
            IfOver::Ask => "Ask",
            IfOver::Reference => "Make it a reference",
            IfOver::Driving => "Keep it driving",
        }
    }
}

/// The id of the window (for tests).
pub const WINDOW_ID: &str = "norse-overconstrain";

/// Say in a `sketch.constrain` call what to do if the dimension would over-constrain the sketch.
pub fn mark_args(args: &mut Value, choice: IfOver) {
    if let Some(o) = args.as_object_mut() {
        o.remove("reference_if_over");
        o.remove("if_over");
    }
    args["if_over"] = json!(match choice {
        IfOver::Ask => "ask",
        IfOver::Reference => "reference",
        IfOver::Driving => "replace",
    });
}

/// What the status line says when a new dimension was kept driving and took the place of
/// others (`actions::said`), or `None` when it replaced nothing.
pub fn replaced_words(result: &Value) -> Option<String> {
    let names: Vec<String> = result["replaced"]
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    if names.is_empty() {
        return None;
    }
    let dim = result["name"].as_str().unwrap_or("The dimension");
    Some(format!(
        "{dim} drives the sketch; it took the place of {} (Undo brings {} back).",
        crate::messages::and_list(&names),
        if names.len() == 1 { "it" } else { "them" }
    ))
}

impl Shell {
    /// The answer of a `sketch.constrain` that a new dimension sent: when the session says the
    /// dimension would over-constrain the sketch and the person is to be asked, the question
    /// opens and the answer is not said as an error. True when it was taken.
    pub fn over_answered(&mut self, name: &str, result: &Value) -> bool {
        if name != "sketch.constrain" {
            return false;
        }
        let Some(e) = &mut self.sketch else {
            return false;
        };
        let sent = e.dim.over_sent.take();
        if result["ok"] == json!(true) {
            return false;
        }
        let Some(args) = sent else {
            return false;
        };
        if result["error"]["code"] != "would_over_constrain" || args["if_over"] != "ask" {
            return false;
        }
        e.busy = false;
        e.dirty = true;
        let words = result["error"]["message"]
            .as_str()
            .unwrap_or("This dimension would over-constrain the sketch.")
            .to_owned();
        e.dim.over_ask = Some((args, words));
        self.notify(
            Severity::Info,
            "That dimension would over-constrain the sketch: choose what it becomes",
        );
        true
    }

    /// The person's choice: send the dimension again as a reference or driving, or not at all
    /// (`None`).
    pub fn over_choose(&mut self, choice: Option<IfOver>) {
        let Some(e) = &mut self.sketch else {
            return;
        };
        let Some((mut args, _)) = e.dim.over_ask.take() else {
            return;
        };
        match choice {
            Some(c @ (IfOver::Reference | IfOver::Driving)) => {
                mark_args(&mut args, c);
                e.send("sketch.constrain", args);
                self.status = format!("{}...", c.label());
            }
            _ => {
                e.dim.placing = None;
                self.status = "The dimension was not added".into();
            }
        }
    }
}

impl Shell {
    /// Settings > Sketch: what a new driving dimension that would over-constrain the sketch
    /// becomes.
    pub(crate) fn settings_over(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("A dimension that would over-constrain");
            let mut c = self.sketch_if_over;
            let options = IfOver::ALL.map(|o| (o, o.label(), o.label()));
            let rs = crate::theme::paint::segmented(ui, &mut c, &options);
            for (r, (_, text, _)) in rs.into_iter().zip(options) {
                crate::tips::on(r, TIP_KEYS[16], text, None);
            }
            self.sketch_if_over = c;
        });
    }
}

/// The question, while one is open: what the dimension becomes. Esc cancels.
pub fn ask_ui(ctx: &Context, shell: &mut Shell) {
    let Some(words) = shell
        .sketch
        .as_ref()
        .and_then(|e| e.dim.over_ask.as_ref())
        .map(|(_, w)| w.clone())
    else {
        return;
    };
    let t = theme::tokens(ctx);
    let head = crate::dialogshell::Head::new("Over-constraining dimension")
        .purpose(Some("Choose what the new dimension becomes."))
        .closable();
    let width = 400.0_f32.min(ctx.content_rect().width() - 2.0 * space::MD);
    let w = egui::Window::new("Over-constraining dimension")
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .resizable(false)
        .collapsible(false)
        .fixed_size(vec2(width, 0.0));
    let mut choice: Option<Option<IfOver>> = None;
    let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW_ID), w, &head, |ui| {
        ui.add(egui::Label::new(RichText::new(&words).color(t.text)).wrap());
        ui.add_space(space::XS);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "A reference dimension shows the size and does not drive it. Keeping it \
                     driving takes out the constraints it repeats or fights (Undo brings them \
                     back).",
                )
                .color(t.text_muted),
            )
            .wrap(),
        );
        crate::dialogshell::footer(ui, Some("Esc cancels"), |ui| {
            let b = crate::dialogshell::primary_button(ui, "Make it a reference", true);
            if crate::tips::on(b, TIP_KEYS[17], "Make it a reference", None).clicked() {
                choice = Some(Some(IfOver::Reference));
            }
            let b = crate::dialogshell::secondary_button(ui, "Keep it driving", true);
            if crate::tips::on(b, TIP_KEYS[18], "Keep it driving", None).clicked() {
                choice = Some(Some(IfOver::Driving));
            }
            let b = crate::dialogshell::secondary_button(ui, "Cancel", true);
            if crate::tips::on(b, TIP_KEYS[19], "Cancel", None).clicked() {
                choice = Some(None);
            }
        });
    });
    if shown.closed || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        choice = Some(None);
    }
    if let Some(c) = choice {
        shell.over_choose(c);
    }
}

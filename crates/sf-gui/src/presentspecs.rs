//! The flat pattern of a sheet-metal part on a drawing with its bend table, and the assembly
//! instructions of an exploded view (wave 4, agent 4.3).
//!
//! Three dialogs under the arrow of the drawing's View Options button, in the pattern of the other
//! view options (pick, type, OK; each sends the one command an agent gives): *Flat Pattern View*
//! (`drawing.add_flat_pattern_view`), *Bend Table* (`drawing.add_bend_table`) and *Assembly Steps*
//! (`drawing.add_assembly_steps`). In the assembly panel, under the exploded views, the list
//! *Assembly order* shows the steps of the chosen view turned round (the order the parts go
//! together in) with a note for each, written with `presentation.set_note`.

use std::collections::HashMap;

use eframe::egui::{self, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::featuredlg::{FieldKind, FieldSpec, Spec, Target};
use crate::shell::Shell;

const fn f(key: &'static str, label: &'static str, kind: FieldKind) -> FieldSpec {
    FieldSpec {
        key,
        label,
        kind,
        when: None,
        and: None,
        required: false,
    }
}

const fn req(key: &'static str, label: &'static str, kind: FieldKind) -> FieldSpec {
    FieldSpec {
        key,
        label,
        kind,
        when: None,
        and: None,
        required: true,
    }
}

const DISPLAY: &[(&str, &str)] = &[
    ("visible", "Only what is seen"),
    ("hidden", "Hidden lines dashed"),
];
const LOOK_FROM: &[(&str, &str)] = &[
    ("iso", "A corner (isometric)"),
    ("front", "The front"),
    ("top", "Above"),
    ("right", "The right"),
    ("left", "The left"),
    ("back", "Behind"),
    ("bottom", "Below"),
];

pub const PRESENT_SPECS: &[Spec] = &[
    Spec {
        button: "Flat Pattern View",
        feature_type: "view:flat",
        command: "drawing.add_flat_pattern_view",
        fixed: &[],
        fields: &[
            req("file", "Sheet-metal part", FieldKind::File),
            f(
                "scale",
                "Scale (blank: fits half the frame)",
                FieldKind::OptNumber,
            ),
            f("display", "Lines", FieldKind::Choice(DISPLAY)),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Bend Table",
        feature_type: "view:bendtable",
        command: "drawing.add_bend_table",
        fixed: &[],
        fields: &[
            req("view", "Bends of the flat view", FieldKind::View),
            f(
                "tags",
                "Write the tags B1, B2 at the bends",
                FieldKind::Check(true),
            ),
            f("bend_lines", "Draw the bend lines", FieldKind::Check(true)),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Assembly Steps",
        feature_type: "view:steps",
        command: "drawing.add_assembly_steps",
        fixed: &[],
        fields: &[
            req("file", "Assembly", FieldKind::File),
            req("explosion", "Exploded view (its name)", FieldKind::Text),
            f("orientation", "Seen from", FieldKind::Choice(LOOK_FROM)),
            f(
                "scale",
                "Scale (blank: fits the cells)",
                FieldKind::OptNumber,
            ),
            f(
                "columns",
                "Pictures in a row (blank: about square)",
                FieldKind::OptNumber,
            ),
            f(
                "notes",
                "Write each step's text under it",
                FieldKind::Check(true),
            ),
        ],
        target: Target::Drawing,
    },
];

/// The tip keys of the panel's controls.
pub const PANEL_KEYS: [&str; 2] = ["present:Step note", "present:Save note"];

/// The tip keys of the fields of these dialogs and of the panel (the buttons' own tips go by
/// their labels).
pub fn tip_keys() -> Vec<String> {
    PRESENT_SPECS
        .iter()
        .flat_map(|s| {
            s.fields
                .iter()
                .map(move |f| format!("field:{}.{}", s.feature_type, f.key))
        })
        .chain(PANEL_KEYS.iter().map(|k| (*k).to_owned()))
        .collect()
}

/// The notes of the steps in an answer to `explode.list`, by (view, step).
pub fn notes_of(list: &Value) -> HashMap<(i64, i64), String> {
    let mut out = HashMap::new();
    for e in list["explosions"].as_array().into_iter().flatten() {
        let view = e["id"].as_i64().unwrap_or(0);
        for s in e["steps"].as_array().into_iter().flatten() {
            if let Some(n) = s["note"].as_str().filter(|n| !n.trim().is_empty()) {
                out.insert((view, s["id"].as_i64().unwrap_or(0)), n.to_owned());
            }
        }
    }
    out
}

/// The assembly steps of an exploded view: (number, the exploded step it is, the parts it fits,
/// its note). The exploded steps are listed in playing order; the assembly takes them the other
/// way round.
pub fn assembly_rows(
    view: &crate::explodeui::ViewRow,
    notes: &HashMap<(i64, i64), String>,
) -> Vec<(usize, i64, String, String)> {
    view.steps
        .iter()
        .rev()
        .enumerate()
        .map(|(k, s)| {
            (
                k + 1,
                s.id,
                s.components.join(", "),
                notes.get(&(view.id, s.id)).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

impl Shell {
    /// The assembly order of the chosen exploded view, under the exploded views of the assembly
    /// panel: a line per step with the parts it fits and a note that can be written.
    pub fn assembly_order_panel(&mut self, ui: &mut egui::Ui) {
        let Some(sel) = self.explo.sel else {
            return;
        };
        let Some(view) = self.explo.views.iter().find(|v| v.id == sel).cloned() else {
            return;
        };
        if view.steps.is_empty() {
            return;
        }
        crate::theme::panel::section(ui, "Assembly order");
        let mut send: Option<(usize, String)> = None;
        for (number, step, parts, note) in assembly_rows(&view, &self.explo.step_notes) {
            ui.label(format!("{number}. Fit {parts}"));
            let id = egui::Id::new(("present_note", sel, step));
            let mut text: String = ui
                .data_mut(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| note.clone());
            ui.horizontal_wrapped(|ui| {
                let name = format!("Note for step {number}");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .id(egui::Id::new(("present_note_edit", sel, step)))
                        .desired_width(130.0)
                        .hint_text("A note for the step"),
                );
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, &name));
                crate::tips::on(r, "present:Step note", &name, None);
                let label = format!("Save note {number}");
                let b = ui.button("Save");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
                if crate::tips::on(b, "present:Save note", &label, None).clicked() {
                    send = Some((number, text.clone()));
                }
            });
            ui.data_mut(|d| d.insert_temp(id, text));
        }
        if let Some((number, note)) = send {
            // shown at once; the list read again below says what the assembly keeps
            if let Some((_, step, _, _)) = assembly_rows(&view, &self.explo.step_notes)
                .into_iter()
                .find(|r| r.0 == number)
            {
                if note.trim().is_empty() {
                    self.explo.step_notes.remove(&(sel, step));
                } else {
                    self.explo
                        .step_notes
                        .insert((sel, step), note.trim().to_owned());
                }
            }
            self.assembly_command(
                "presentation.set_note",
                json!({"explosion": sel, "number": number, "note": note}),
            );
            // the exploded views are read again, with the note on its step
            self.assembly_command("explode.list", json!({}));
        }
    }
}

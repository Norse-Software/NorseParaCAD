//! Changing, suppressing and deleting a constraint of an assembly from its row in the Assembly
//! panel: a right-click menu (Edit, Suppress or Put back, Delete) and a double click on the row
//! (there is no room for another button in the row). Edit opens the constraint's own dialog (Mate, Flush, Angle ...)
//! filled with what it holds now; OK sends only what was changed to `assembly.set_constraint`,
//! which keeps the constraint's id and name. The view shows the change before OK, as when it was
//! made. Every change is one step to undo.

use eframe::egui;
use serde_json::{Map, Value, json};

use crate::featuredlg::{self, Spec, Target};
use crate::featureui::{DialogLayout, FeatureDialog};
use crate::shell::Shell;

/// The tips of the controls of this file.
pub const TIP_KEYS: [&str; 3] = [
    "assembly menu Edit constraint",
    "assembly menu Suppress constraint",
    "assembly menu Delete constraint",
];

/// The tips of the Adaptive dialog's fields (asmspecs.rs).
pub const ADAPTIVE_FIELDS: [&str; 4] = [
    "field:component:adaptive.occurrence",
    "field:component:adaptive.parameter",
    "field:component:adaptive.least",
    "field:component:adaptive.most",
];

/// Every tip key this file, the Adaptive dialog and the lists of planes and axes use (for the tips
/// test).
pub fn tip_keys() -> Vec<String> {
    TIP_KEYS
        .iter()
        .chain(ADAPTIVE_FIELDS.iter())
        .chain(crate::datumpick::TIP_KEYS.iter())
        .map(|k| (*k).to_owned())
        .collect()
}

/// What the menu of a constraint's row asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintAct {
    Edit,
    /// Leave it out of the solve (true) or put it back (false).
    Suppress(bool),
    Delete,
}

/// Whether a dialog being changed is a constraint's (its OK goes to `assembly.set_constraint`).
pub fn edits(spec: &Spec) -> bool {
    spec.target == Target::Assembly && spec.feature_type.starts_with("constraint:")
}

fn same(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::String(a), Value::Number(b)) => a.trim().parse::<f64>().ok() == b.as_f64(),
        (Value::Number(a), Value::String(b)) => b.trim().parse::<f64>().ok() == a.as_f64(),
        (Value::String(a), Value::String(b)) => a.trim() == b.trim(),
        _ => old == new,
    }
}

/// The arguments of `assembly.set_constraint` for a constraint's dialog: what differs from what it
/// held (`was`, the constraint's `picks`), a limit emptied in the dialog taken away.
pub fn request(
    spec: &Spec,
    values: &Map<String, Value>,
    id: i64,
    was: &Value,
) -> Result<Value, String> {
    let args = featuredlg::args(spec, values)?;
    let mut out = json!({"constraint": id});
    if let Some(o) = args.as_object() {
        for (k, v) in o {
            if spec.fixed.iter().any(|(fk, _)| fk == k) {
                continue;
            }
            if was.get(k).is_some_and(|old| same(old, v)) {
                continue;
            }
            // a box left unticked that was never ticked is no change
            if v == &json!(false) && was.get(k).is_none_or(Value::is_null) {
                continue;
            }
            out[k] = v.clone();
        }
        for key in ["least", "most"] {
            if !o.contains_key(key) && was.get(key).is_some_and(|x| !x.is_null()) {
                out[key] = Value::Null;
            }
        }
    }
    Ok(out)
}

/// The entries of a constraint's right-click menu; the one clicked.
pub fn constraint_menu(
    ui: &mut egui::Ui,
    c: &sf_bridge::AssemblyConstraint,
) -> Option<ConstraintAct> {
    let mut chosen = None;
    let no_dialog = featuredlg::spec_of_type(&format!("constraint:{}", c.kind))
        .is_none()
        .then_some("This kind of constraint has no dialog: change it in the row.");
    if crate::tips::button(
        ui,
        "Edit...",
        Some(&format!("{} menu Edit", c.name)),
        TIP_KEYS[0],
        no_dialog,
    )
    .clicked()
    {
        chosen = Some(ConstraintAct::Edit);
        ui.close();
    }
    let label = if c.suppressed { "Put back" } else { "Suppress" };
    if crate::tips::button(
        ui,
        label,
        Some(&format!("{} menu {label}", c.name)),
        TIP_KEYS[1],
        None,
    )
    .clicked()
    {
        chosen = Some(ConstraintAct::Suppress(!c.suppressed));
        ui.close();
    }
    ui.separator();
    if crate::tips::button(
        ui,
        "Delete",
        Some(&format!("{} menu Delete", c.name)),
        TIP_KEYS[2],
        None,
    )
    .clicked()
    {
        chosen = Some(ConstraintAct::Delete);
        ui.close();
    }
    chosen
}

impl Shell {
    /// Open the dialog of a constraint, filled with what it holds now.
    pub fn constraint_edit_open(&mut self, c: &sf_bridge::AssemblyConstraint) {
        let Some(spec) = featuredlg::spec_of_type(&format!("constraint:{}", c.kind)) else {
            self.status = format!(
                "{} is a {} constraint, which has no dialog: change it in the row",
                c.name, c.kind
            );
            return;
        };
        let mut was = if c.picks.is_object() {
            c.picks.clone()
        } else {
            json!({})
        };
        // the offset and the flip as the list shows them, should the answer be an older one
        if was.get("offset").is_none() {
            was["offset"] = json!(c.offset);
        }
        if was.get("flip").is_none() {
            was["flip"] = json!(c.flip);
        }
        let values = featuredlg::from_feature(spec, &was);
        let token = self.next_token();
        self.dialog = Some(FeatureDialog {
            spec,
            values,
            editing: Some((c.id, was)),
            asked: None,
            inflight: false,
            inflight_since: None,
            token,
            error: None,
            missing: None,
            showing: false,
            previews: 0,
            layout: DialogLayout::default(),
        });
        self.status = format!(
            "{} (change){}",
            spec.button,
            crate::featureui::fill_in_hint(Target::Assembly)
        );
    }

    /// Do what the menu (or a button) of a constraint's row asked for.
    pub fn constraint_act(&mut self, c: &sf_bridge::AssemblyConstraint, act: ConstraintAct) {
        match act {
            ConstraintAct::Edit => self.constraint_edit_open(c),
            ConstraintAct::Suppress(s) => self.assembly_command(
                "assembly.set_constraint",
                json!({"constraint": c.id, "suppressed": s}),
            ),
            ConstraintAct::Delete => {
                self.assembly_command("assembly.remove_constraint", json!({"constraint": c.id}));
            }
        }
    }
}

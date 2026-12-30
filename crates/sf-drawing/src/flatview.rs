//! A sheet-metal part drawn flat, and the steps of an assembly drawn one at a time.
//!
//! A view of a sheet-metal part can show its flat blank instead of the folded part: the view keeps
//! `flat_pattern: true` beside its other settings, and the generator then draws a plate of the
//! sheet's thickness with the outline of the flat pattern (the same numbers the part's
//! `sheetmetal.flat_pattern` gives, asked of the part file through its own commands). A view of an
//! exploded assembly can keep `trail_steps`, the numbers of the steps whose trails it draws; a
//! picture of one assembly step draws only the trail of that step.

use std::path::Path;

use serde_json::{Value, json};
use sf_core::command::CommandRegistry;
use sf_core::model::DocKind;
use sf_core::session::Session;
use sf_kernel::Shape;

use crate::model::View;

/// The key on a view that says it shows the flat blank of a sheet-metal part.
pub const FLAT_KEY: &str = "flat_pattern";
/// The key on a view of an exploded assembly with the numbers of the steps whose trails it draws.
pub const TRAIL_KEY: &str = "trail_steps";

/// Whether the view shows the flat blank of its part rather than the folded part.
pub fn is_flat(view: &View) -> bool {
    view.extra.get(FLAT_KEY).and_then(Value::as_bool) == Some(true)
}

/// The numbers of the steps a view draws trails for (from 1, in playing order); empty for all.
pub fn trail_steps(view: &View) -> Vec<usize> {
    view.extra
        .get(TRAIL_KEY)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_u64)
                .filter_map(|n| usize::try_from(n).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Keep only the trails of the steps the view asks for (all of them when it names none).
pub fn keep_trails<T>(view: &View, steps: Vec<(T, T, usize)>) -> Vec<(T, T, usize)> {
    let wanted = trail_steps(view);
    if wanted.is_empty() {
        return steps;
    }
    steps
        .into_iter()
        .filter(|(_, _, n)| wanted.contains(n))
        .collect()
}

/// What the part in a file answers to `sheetmetal.flat_pattern`: the outline, the bend lines with
/// their angle, direction, radius and allowance, the sheet's thickness and K-factor.
pub fn flat_pattern_of(path: &Path, variant: Option<&str>) -> Result<Value, String> {
    let file = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let document = sf_assembly::variants::read_variant(path, variant).map_err(|e| e.0)?;
    if document.kind != DocKind::Part {
        return Err(format!(
            "{file} is a {}, not a sheet-metal part, so it has no flat pattern",
            document.kind.as_str()
        ));
    }
    let mut registry = CommandRegistry::new();
    sf_part::commands::register(&mut registry);
    let mut session = Session::new();
    session.project_dir = path.parent().map(Path::to_path_buf);
    let id = session.add_document(document, Some(path.to_path_buf()));
    let reply = registry.call(
        &mut session,
        "sheetmetal.flat_pattern",
        json!({ "doc": id }),
    );
    let v = reply.0;
    if v["ok"] == json!(true) {
        Ok(v["result"].clone())
    } else {
        let why = v["error"]["message"]
            .as_str()
            .unwrap_or("the flat pattern could not be made");
        Err(format!("{file}: {why}"))
    }
}

/// What a flat-pattern answer says is not in it, or not wholly: one sentence each.
pub fn notes_of(flat: &Value) -> Vec<String> {
    flat["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["text"].as_str().map(str::to_owned))
        .collect()
}

/// The flat blank of the sheet-metal part in a file.
pub fn flat_shape(path: &Path, variant: Option<&str>) -> Result<Shape, String> {
    flat_shape_noted(path, variant).map(|(s, _)| s)
}

/// The same, with what it leaves out.
pub fn flat_shape_noted(
    path: &Path,
    variant: Option<&str>,
) -> Result<(Shape, Vec<String>), String> {
    let flat = flat_pattern_of(path, variant)?;
    Ok((sf_part::flat_blank::blank_of(&flat)?, notes_of(&flat)))
}

//! Where the print recipe of a part is kept: one extra member of the project file,
//! `extra/print.json`, in the document's `extra` map (as the sculpts and the animations are).
//! Because it sits inside the document, undo and redo carry it, a save writes it and a file
//! without it simply has no recipe (and opens as before).

use crate::model::Recipe;
use sf_core::command::CommandError;
use sf_core::model::Document as Doc;
use sf_core::session::Session;
use sf_part::commands::part_id;

/// The name of the member in the document's extra map.
pub const MEMBER: &str = "print.json";

/// The newest layout of the member this build reads and writes.
pub const STORE_VERSION: u32 = 1;

pub fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn bad_data(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "bad_print_data",
        format!("The print recipe of this document cannot be read: {detail}"),
    )
    .with_hint(
        "The member `extra/print.json` of the file is damaged or was written by a newer version.",
    )
}

/// The recipe a document holds, or None when it has none.
pub fn read(doc: &Doc) -> Result<Option<Recipe>, CommandError> {
    let Some(value) = doc.extra.get(MEMBER) else {
        return Ok(None);
    };
    let recipe: Recipe = serde_json::from_value(value.clone()).map_err(bad_data)?;
    if recipe.version > STORE_VERSION {
        return Err(bad_data(format!(
            "version {} is newer than {STORE_VERSION}",
            recipe.version
        )));
    }
    recipe.validate().map_err(bad_data)?;
    Ok(Some(recipe))
}

/// Put the recipe in the document.
pub fn write(recipe: &Recipe, doc: &mut Doc) -> Result<(), CommandError> {
    recipe.validate().map_err(invalid)?;
    let value = serde_json::to_value(recipe).map_err(|e| {
        CommandError::new(
            "internal_error",
            format!("The print recipe cannot be stored: {e}"),
        )
    })?;
    doc.extra.insert(MEMBER.to_owned(), value);
    Ok(())
}

/// Take the recipe out of the document.
pub fn remove(doc: &mut Doc) -> bool {
    doc.extra.shift_remove(MEMBER).is_some()
}

/// The recipe of a part (the default one when it has none yet) and the part's document id.
pub fn load(s: &mut Session, doc: Option<&str>) -> Result<(String, Recipe, bool), CommandError> {
    let id = part_id(s, doc)?;
    let (_, entry) = s.entry(Some(&id))?;
    let (mut recipe, exists) = match read(&entry.doc)? {
        Some(r) => (r, true),
        None => (Recipe::default(), false),
    };
    recipe.skins = skins_of(&entry.doc)?;
    Ok((id, recipe, exists))
}

/// The sculpts of the document that hang on a body of the part: `(body, sculpt)`, in the
/// order of the sculpts. A sculpt on a box, cylinder or sphere frame is not a body and is not
/// listed.
pub fn skins_of(doc: &Doc) -> Result<Vec<(String, String)>, CommandError> {
    let store = sf_sculpt::commands::store::Store::read(doc)?;
    Ok(store
        .sculpts
        .iter()
        .filter_map(|e| {
            e.sculpt
                .brep
                .as_ref()
                .map(|b| (b.body.clone(), e.name.clone()))
        })
        .collect())
}

/// Change the recipe of a part in this command's undo step (it is made when the part has none).
/// An error from `f` leaves the document as it was.
pub fn edit<R>(
    s: &mut Session,
    doc: Option<&str>,
    f: impl FnOnce(&mut Recipe) -> Result<R, CommandError>,
) -> Result<(String, R), CommandError> {
    let (id, mut recipe, _) = load(s, doc)?;
    let r = f(&mut recipe)?;
    write(&recipe, s.document_mut(Some(&id))?)?;
    Ok((id, r))
}

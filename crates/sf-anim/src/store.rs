//! Where the animations of a document are kept: one extra member of the project file,
//! `extra/animation.json`, in the document's `extra` map (as the sculpts are). Because it sits
//! inside the document, undo and redo carry it, a save writes it and a file without it simply
//! has no animations.

use crate::model::Animation;
use serde::{Deserialize, Serialize};
use sf_core::command::CommandError;
use sf_core::model::Document as Doc;
use sf_core::session::Session;

/// The name of the member in the document's extra map.
pub const MEMBER: &str = "animation.json";

/// The newest layout of the member this build reads and writes.
pub const STORE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Store {
    pub version: u32,
    pub animations: Vec<Animation>,
}

impl Default for Store {
    fn default() -> Self {
        Store {
            version: STORE_VERSION,
            animations: Vec::new(),
        }
    }
}

pub fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn bad_data(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "bad_animation_data",
        format!("The animation data of this document cannot be read: {detail}"),
    )
    .with_hint(
        "The member `extra/animation.json` of the file is damaged or was written by a newer version.",
    )
}

impl Store {
    /// The animations a document holds (none when it has no member).
    pub fn read(doc: &Doc) -> Result<Store, CommandError> {
        let Some(value) = doc.extra.get(MEMBER) else {
            return Ok(Store::default());
        };
        let store: Store = serde_json::from_value(value.clone()).map_err(bad_data)?;
        if store.version > STORE_VERSION {
            return Err(bad_data(format!(
                "version {} is newer than {STORE_VERSION}",
                store.version
            )));
        }
        for (i, a) in store.animations.iter().enumerate() {
            a.validate().map_err(bad_data)?;
            if store.animations[..i].iter().any(|o| o.name == a.name) {
                return Err(bad_data(format!("two animations are called `{}`", a.name)));
            }
        }
        Ok(store)
    }

    /// Put the animations back; a document without any has no member at all.
    pub fn write(&self, doc: &mut Doc) -> Result<(), CommandError> {
        if self.animations.is_empty() {
            doc.extra.shift_remove(MEMBER);
            return Ok(());
        }
        let value = serde_json::to_value(self).map_err(|e| {
            CommandError::new(
                "internal_error",
                format!("The animation cannot be stored: {e}"),
            )
        })?;
        doc.extra.insert(MEMBER.to_owned(), value);
        Ok(())
    }

    pub fn names(&self) -> Vec<String> {
        self.animations.iter().map(|a| a.name.clone()).collect()
    }

    /// The animation called `name`, or the only one when no name is given.
    pub fn find(&self, name: Option<&str>) -> Result<usize, CommandError> {
        match name {
            Some(n) => self
                .animations
                .iter()
                .position(|a| a.name == n)
                .ok_or_else(|| {
                    CommandError::new(
                        "unknown_animation",
                        format!("There is no animation called `{n}`."),
                    )
                    .with_hint(if self.animations.is_empty() {
                        "This document has no animations. Make one with anim.create.".to_owned()
                    } else {
                        format!("Animations: {}.", self.names().join(", "))
                    })
                }),
            None => match self.animations.len() {
                0 => Err(
                    CommandError::new("no_animation", "This document has no animation.")
                        .with_hint("Make one with anim.create."),
                ),
                1 => Ok(0),
                _ => Err(CommandError::new(
                    "ambiguous_animation",
                    "The document has more than one animation, so `animation` must say which.",
                )
                .with_hint(format!("Animations: {}.", self.names().join(", ")))),
            },
        }
    }
}

/// Change one animation of a document. The change is part of the command's undo step, and an
/// error from `f` leaves the document as it was (the session puts it back).
pub fn edit<R>(
    s: &mut Session,
    doc: Option<&str>,
    animation: Option<&str>,
    f: impl FnOnce(&mut Animation) -> Result<R, CommandError>,
) -> Result<R, CommandError> {
    let d = s.document_mut(doc)?;
    let mut store = Store::read(d)?;
    let at = store.find(animation)?;
    let r = f(&mut store.animations[at])?;
    store.write(d)?;
    Ok(r)
}

/// A copy of one animation (and the id of the document it is in).
pub fn load(
    s: &mut Session,
    doc: Option<&str>,
    animation: Option<&str>,
) -> Result<(String, Animation), CommandError> {
    let (id, entry) = s.entry(doc)?;
    let id = id.to_owned();
    let store = Store::read(&entry.doc)?;
    let at = store.find(animation)?;
    Ok((id, store.animations[at].clone()))
}

//! Numbered revisions of a document, kept beside it.
//!
//! `bracket.sforge` keeps its revisions in `bracket.revisions/`: one `.sforge` per revision
//! (`r0001.sforge`, `r0002.sforge` …, each a complete document whose paths are valid from the
//! revisions folder) and `index.json` with the number, note, author, time and lifecycle state of
//! each. Revisions are only ever added; restoring one never deletes the others.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sf_core::command::CommandError;

/// One line of the index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub n: u32,
    pub file: String,
    pub note: String,
    #[serde(default)]
    pub who: String,
    pub when: String,
    /// The lifecycle state the document was in.
    pub state: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    #[serde(default)]
    v: u32,
    #[serde(default)]
    revisions: Vec<Revision>,
}

/// The folder of a document's revisions.
pub fn folder_of(document: &Path) -> PathBuf {
    let stem = document
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_owned());
    document.with_file_name(format!("{stem}.revisions"))
}

fn index_path(folder: &Path) -> PathBuf {
    folder.join("index.json")
}

/// The revisions there are, oldest first. A folder without an index has none.
pub fn list(folder: &Path) -> Result<Vec<Revision>, CommandError> {
    let path = index_path(folder);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    serde_json::from_str::<Index>(&text)
        .map(|i| i.revisions)
        .map_err(|e| {
            CommandError::new(
                "unreadable_revisions",
                format!(
                    "The list of revisions {} cannot be read: {e}.",
                    path.display()
                ),
            )
        })
}

/// The number the next revision gets.
pub fn next_number(list: &[Revision]) -> u32 {
    list.iter().map(|r| r.n).max().unwrap_or(0) + 1
}

/// The file of revision `n`.
pub fn file_of(folder: &Path, n: u32) -> PathBuf {
    folder.join(format!("r{n:04}.sforge"))
}

/// Add a line to the index.
pub fn add(folder: &Path, revision: Revision) -> Result<(), CommandError> {
    let mut revisions = list(folder)?;
    revisions.push(revision);
    let index = Index { v: 1, revisions };
    let text = serde_json::to_string_pretty(&index).unwrap_or_default();
    let path = index_path(folder);
    std::fs::write(&path, text).map_err(|e| {
        CommandError::new(
            "file_error",
            format!(
                "The list of revisions {} could not be written: {e}.",
                path.display()
            ),
        )
    })
}

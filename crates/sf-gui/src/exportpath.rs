//! Where an export goes when its file name has no folder. A bare name typed in a field (`Part2.nc`
//! in Post Process) went to the folder the program was started from, which nobody sees (in a
//! real window a G-code file landed in the source folder). Now a name without a folder goes to
//! the folder of the document, or, for a document with no file yet, to the person's Documents
//! folder (the desktop's own, from `user-dirs.dirs`), else the home folder. `~/` means the home
//! folder. The window shows the full path before anything is written.

use std::path::{Path, PathBuf};

use crate::shell::Shell;

/// The person's Documents folder: `XDG_DOCUMENTS_DIR`, else what the desktop's `user-dirs.dirs`
/// says, when that folder is there; else `None`.
pub fn documents_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|c| !c.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".config")));
    let from_env = std::env::var_os("XDG_DOCUMENTS_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from);
    let from_file = config
        .and_then(|c| std::fs::read_to_string(c.join("user-dirs.dirs")).ok())
        .and_then(|t| documents_in_user_dirs(&t, home.as_deref()));
    from_env.or(from_file).filter(|d| d.is_dir())
}

/// The Documents folder as a `user-dirs.dirs` file names it (`XDG_DOCUMENTS_DIR="$HOME/Docs"`).
pub fn documents_in_user_dirs(text: &str, home: Option<&Path>) -> Option<PathBuf> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("XDG_DOCUMENTS_DIR="))?;
    let value = line["XDG_DOCUMENTS_DIR=".len()..].trim().trim_matches('"');
    if let Some(rest) = value.strip_prefix("$HOME") {
        let rest = rest.trim_start_matches('/');
        return Some(home?.join(rest));
    }
    let p = PathBuf::from(value);
    p.is_absolute().then_some(p)
}

/// The full path of `typed`: an absolute path as it is, `~/...` in the home folder, anything else
/// in `folder`.
pub fn resolve(typed: &str, folder: &Path, home: Option<&Path>) -> PathBuf {
    let typed = typed.trim();
    if let (Some(rest), Some(h)) = (typed.strip_prefix("~/"), home) {
        return h.join(rest);
    }
    let p = Path::new(typed);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    folder.join(p)
}

/// The folder a bare name goes to: the document's folder; else the Documents folder, else the
/// home folder, else `.`. A session kept to a project folder (a check run) writes only there,
/// so there a document outside it, or with no file, uses the project folder.
pub fn folder_for(
    doc_dir: Option<PathBuf>,
    project: Option<PathBuf>,
    documents: impl FnOnce() -> Option<PathBuf>,
    home: Option<PathBuf>,
) -> PathBuf {
    let doc_dir = doc_dir.filter(|d| project.as_ref().is_none_or(|p| d.starts_with(p)));
    doc_dir
        .or(project)
        .or_else(documents)
        .or(home)
        .unwrap_or_else(|| PathBuf::from("."))
}

impl Shell {
    /// The folder an export with a bare file name goes to (see [`folder_for`]).
    pub fn export_folder(&self) -> PathBuf {
        let doc_dir = (!self.home)
            .then(|| self.docs.get(self.active))
            .flatten()
            .and_then(|d| d.path.as_deref())
            .and_then(|p| Path::new(p).parent())
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf);
        let project = self.live.as_ref().and_then(|l| l.project.clone());
        folder_for(
            doc_dir,
            project,
            documents_dir,
            std::env::var_os("HOME").map(PathBuf::from),
        )
    }

    /// The full path an export of `typed` is written to.
    pub fn export_path(&self, typed: &str) -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        resolve(typed, &self.export_folder(), home.as_deref())
    }
}

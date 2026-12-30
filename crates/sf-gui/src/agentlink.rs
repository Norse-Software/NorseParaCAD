//! The fixed name an AI program starts this program by.
//!
//! An AppImage has the version in its file name and may be moved, so a path pasted into an AI
//! program would stop working. The copy buttons in Settings therefore make a link
//! `~/.local/bin/norseparacad` that points at the AppImage that runs now, and give that path. The
//! link is made only when a copy button is pressed; later starts of an AppImage only point an
//! existing link of ours at themselves (a new file name after a manual download).

use std::path::{Path, PathBuf};

/// Where the link is: `~/.local/bin/norseparacad`.
pub fn link_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(
        Path::new(&home)
            .join(".local/bin")
            .join(sf_core::names::BINARY),
    )
}

/// The AppImage this runs from, when it does.
pub fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
}

/// Make the link at `link` point at `target` (replacing a link of ours, never a real file).
pub fn ensure_at(link: &Path, target: &Path) -> Result<(), String> {
    if let Ok(meta) = std::fs::symlink_metadata(link) {
        if !meta.file_type().is_symlink() {
            return Err(format!(
                "{} is a file of its own: it is left as it is",
                link.display()
            ));
        }
        if std::fs::read_link(link).ok().as_deref() == Some(target) {
            return Ok(());
        }
        std::fs::remove_file(link).map_err(|e| format!("{}: {e}", link.display()))?;
    } else if let Some(dir) = link.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::os::unix::fs::symlink(target, link).map_err(|e| format!("{}: {e}", link.display()))
}

/// For the copy buttons: the fixed link to the running AppImage (made now), or the path of what
/// runs when there is no AppImage or the link cannot be made.
pub fn command_made() -> String {
    if let (Some(link), Some(app)) = (link_path(), appimage())
        && ensure_at(&link, &app).is_ok()
    {
        return link.display().to_string();
    }
    crate::settingsui::connect_command()
}

/// What Settings shows before a button is pressed: the link's path when there is an AppImage.
pub fn command_shown() -> String {
    match (link_path(), appimage()) {
        (Some(link), Some(_)) => link.display().to_string(),
        _ => crate::settingsui::connect_command(),
    }
}

/// At start: a link of ours that points elsewhere is pointed at this AppImage. Nothing is made.
pub fn refresh_if_present() {
    if let (Some(link), Some(app)) = (link_path(), appimage())
        && std::fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink())
        && std::fs::read_link(&link).is_ok_and(|t| {
            // only one that leads to an AppImage of this program
            t.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("NorseParaCAD"))
        })
    {
        let _ = ensure_at(&link, &app);
    }
}

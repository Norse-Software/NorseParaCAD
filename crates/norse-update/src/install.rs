//! Where the app runs from, and the file swap.
//!
//! An update is installed only when the app runs from an AppImage: the AppImage runtime sets `APPIMAGE` to the file's path. The new file
//! is downloaded next to it as `<file>.new`, made executable, the current file is kept as `<file>.old` (one only, an older one is
//! replaced) and `<file>.new` is renamed over `<file>`. `rename` within one folder is atomic, so `<file>` is always either the old or
//! the new version, never missing or half written. If anything fails before the rename, the app's file is untouched and `.new` is
//! removed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorKind, Result};

/// The variable the AppImage runtime sets to the path of the running AppImage.
pub const APPIMAGE_ENV: &str = "APPIMAGE";

/// What the app runs from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// An AppImage file that can be replaced.
    AppImage(PathBuf),
    /// Anything else (a package, a build from source, an AppImage that cannot be written): why.
    Elsewhere(Error),
}

impl Target {
    /// The running process (`APPIMAGE`).
    pub fn current() -> Target {
        Target::from_env(std::env::var_os(APPIMAGE_ENV))
    }

    /// From a value of `APPIMAGE` (tests).
    pub fn from_env(v: Option<OsString>) -> Target {
        let Some(v) = v.filter(|v| !v.is_empty()) else {
            return Target::Elsewhere(Error::new(
                ErrorKind::NotAppImage,
                "the app does not run from an AppImage (APPIMAGE is not set)",
            ));
        };
        let p = PathBuf::from(v);
        if !p.is_absolute() {
            return Target::Elsewhere(Error::new(
                ErrorKind::NotAppImage,
                format!("APPIMAGE is not an absolute path: {}", p.display()),
            ));
        }
        match writable(&p) {
            Ok(()) => Target::AppImage(p),
            Err(e) => Target::Elsewhere(e),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        match self {
            Target::AppImage(p) => Some(p),
            Target::Elsewhere(_) => None,
        }
    }
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// `<file>.new`
pub fn new_path(p: &Path) -> PathBuf {
    with_suffix(p, ".new")
}

/// `<file>.old`
pub fn old_path(p: &Path) -> PathBuf {
    with_suffix(p, ".old")
}

/// The file is a regular file that is not read-only, and a new file can be made in its folder (tried with a probe file).
pub fn writable(p: &Path) -> Result<()> {
    let meta = std::fs::metadata(p)
        .map_err(|e| Error::new(ErrorKind::NotAppImage, format!("{}: {e}", p.display())))?;
    if !meta.is_file() {
        return Err(Error::new(
            ErrorKind::NotAppImage,
            format!("{} is not a file", p.display()),
        ));
    }
    if meta.permissions().readonly() {
        return Err(Error::new(
            ErrorKind::NotWritable,
            format!("{} is read-only", p.display()),
        ));
    }
    let probe = with_suffix(p, ".update-probe");
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(e) => Err(Error::new(
            ErrorKind::NotWritable,
            format!("cannot write next to {}: {e}", p.display()),
        )),
    }
}

/// Makes `new` executable with the permissions of `target` (plus execute for everyone who may read it), keeps `target` as
/// `<target>.old` and renames `new` over `target`. Returns the path of `.old` when it could be kept.
pub fn swap(target: &Path, new: &Path) -> Result<Option<PathBuf>> {
    let fail = |e: Error| {
        let _ = std::fs::remove_file(new);
        e
    };
    let meta = std::fs::metadata(target)
        .map_err(|e| fail(Error::io(&target.display().to_string(), &e)))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o7777;
        let mode = mode | ((mode & 0o444) >> 2) | 0o100;
        std::fs::set_permissions(new, std::fs::Permissions::from_mode(mode))
            .map_err(|e| fail(Error::io("chmod", &e)))?;
    }
    #[cfg(not(unix))]
    let _ = meta;
    // The copy of the current file under a temporary name first, so an older `.old` survives until the swap succeeded.
    let old = old_path(target);
    let old_tmp = with_suffix(target, ".old.tmp");
    let _ = std::fs::remove_file(&old_tmp);
    let kept = std::fs::hard_link(target, &old_tmp)
        .or_else(|_| std::fs::copy(target, &old_tmp).map(|_| ()))
        .is_ok();
    if let Err(e) = std::fs::rename(new, target) {
        let _ = std::fs::remove_file(&old_tmp);
        return Err(fail(Error::io(
            &format!("rename to {}", target.display()),
            &e,
        )));
    }
    if kept && std::fs::rename(&old_tmp, &old).is_ok() {
        Ok(Some(old))
    } else {
        let _ = std::fs::remove_file(&old_tmp);
        Ok(None)
    }
}

/// Starts the (new) AppImage as a new process, without the AppImage variables of this one. The caller then quits.
pub fn restart(appimage: &Path) -> Result<()> {
    let mut c = std::process::Command::new(appimage);
    for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        c.env_remove(v);
    }
    if let Some(dir) = appimage.parent() {
        c.current_dir(dir);
    }
    c.stdin(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| Error::io(&format!("start {}", appimage.display()), &e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, s: &str) {
        std::fs::write(p, s).unwrap();
    }

    #[test]
    fn target_needs_an_absolute_writable_file() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("App.AppImage");
        assert!(
            matches!(Target::from_env(None), Target::Elsewhere(e) if e.kind == ErrorKind::NotAppImage)
        );
        assert!(matches!(
            Target::from_env(Some("".into())),
            Target::Elsewhere(_)
        ));
        assert!(matches!(
            Target::from_env(Some("rel/App.AppImage".into())),
            Target::Elsewhere(_)
        ));
        assert!(
            matches!(Target::from_env(Some(f.clone().into())), Target::Elsewhere(e) if e.kind == ErrorKind::NotAppImage),
            "missing file"
        );
        write(&f, "v1");
        assert_eq!(
            Target::from_env(Some(f.clone().into())),
            Target::AppImage(f.clone())
        );
        assert!(
            !d.path().join("App.AppImage.update-probe").exists(),
            "the probe is removed"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o444)).unwrap();
            assert!(
                matches!(Target::from_env(Some(f.clone().into())), Target::Elsewhere(e) if e.kind == ErrorKind::NotWritable)
            );
        }
    }

    #[test]
    fn swap_keeps_one_old_and_makes_the_new_one_executable() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("App.AppImage");
        write(&f, "v1");
        write(&old_path(&f), "v0");
        write(&new_path(&f), "v2");
        let old = swap(&f, &new_path(&f)).unwrap();
        assert_eq!(old, Some(old_path(&f)));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "v2");
        assert_eq!(
            std::fs::read_to_string(old_path(&f)).unwrap(),
            "v1",
            "the one before replaces the older .old"
        );
        assert!(!new_path(&f).exists());
        let names: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_ne!(
                std::fs::metadata(&f).unwrap().permissions().mode() & 0o100,
                0,
                "executable"
            );
        }
    }

    #[test]
    fn a_failed_swap_leaves_the_app_untouched() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("App.AppImage");
        write(&f, "v1");
        // No .new file: chmod fails, nothing changes.
        assert!(swap(&f, &new_path(&f)).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "v1");
        assert!(!old_path(&f).exists() && !d.path().join("App.AppImage.old.tmp").exists());
    }
}

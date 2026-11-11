//! What the program says when the machine has no Vulkan driver at all.
//!
//! The AppImage does not carry a graphics driver (that is the system's job), so on a machine with
//! none the window cannot open. The person then gets one clear message, in a dialog when the
//! desktop has a small dialog program, and always on the error output.

/// The message, word for word.
pub const MESSAGE: &str = "Norse ParaCAD needs a Vulkan-capable graphics driver. No Vulkan device was found. \
Install your distribution's Vulkan driver package (for example mesa-vulkan-drivers on Ubuntu/Debian, \
vulkan-radeon / vulkan-intel / nvidia-utils on Arch) and try again.";

/// The dialog programs tried in turn, as (program, arguments before the text). `has_display` is
/// whether the session has a display at all; without one nothing is tried.
pub fn dialog_candidates(has_display: bool) -> Vec<(&'static str, Vec<&'static str>)> {
    if !has_display {
        return Vec::new();
    }
    vec![
        (
            "zenity",
            vec!["--error", "--title=Norse ParaCAD", "--no-markup", "--text"],
        ),
        ("kdialog", vec!["--title", "Norse ParaCAD", "--error"]),
        ("xmessage", vec!["-center"]),
    ]
}

/// Print the message (with the driver's own error as a second line when there is one) and try a
/// dialog. Does not exit.
pub fn show(detail: Option<&str>) {
    eprintln!("{MESSAGE}");
    if let Some(d) = detail {
        eprintln!("(detail: {d})");
    }
    let has_display = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
    for (prog, args) in dialog_candidates(has_display) {
        let done = std::process::Command::new(prog)
            .args(args)
            .arg(MESSAGE)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if done.is_ok() {
            return; // the program exists and ran (whatever button was pressed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_is_the_agreed_one() {
        assert_eq!(
            MESSAGE,
            "Norse ParaCAD needs a Vulkan-capable graphics driver. No Vulkan device was found. \
Install your distribution's Vulkan driver package (for example mesa-vulkan-drivers on Ubuntu/Debian, \
vulkan-radeon / vulkan-intel / nvidia-utils on Arch) and try again."
        );
        assert!(!MESSAGE.contains('\n'));
    }

    #[test]
    fn a_dialog_is_tried_only_with_a_display() {
        assert!(dialog_candidates(false).is_empty());
        let c = dialog_candidates(true);
        assert!(c.iter().any(|(p, _)| *p == "zenity"));
        assert!(c.iter().all(|(p, _)| !p.is_empty()));
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The three headlines of the Print Check window and their colours (green, amber, red), chosen
//! from `status` of `print.check`; an older answer without it falls back to `ready`.

use eframe::egui::Color32;
use serde_json::json;
use sf_gui::printui::check_headline;

#[test]
fn the_headline_follows_the_status_and_has_its_own_colour() {
    let (t, green) = check_headline(&json!({"status": "ready", "ready": true}));
    assert_eq!(t, "Ready: nothing to warn about");
    let (t, amber) = check_headline(&json!({"status": "needs_attention", "ready": true}));
    assert_eq!(t, "Needs attention: the print is possible, see the notes");
    let (t, red) = check_headline(&json!({"status": "stopped", "ready": false}));
    assert_eq!(t, "Stopped: see the issues");
    assert!(green != amber && amber != red && green != red);
    assert_eq!(red, Color32::from_rgb(220, 80, 70));
    // `ready` true must not hide attention
    assert_ne!(
        check_headline(&json!({"status": "needs_attention", "ready": true})).0,
        "Ready: nothing to warn about"
    );
    // no status: judged by `ready`
    assert_eq!(
        check_headline(&json!({"ready": true})).0,
        "Ready: nothing to warn about"
    );
    assert_eq!(
        check_headline(&json!({"ready": false})).0,
        "Stopped: see the issues"
    );
}

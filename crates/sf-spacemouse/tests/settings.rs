#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tuning that is kept between runs: written out and read back, with what is missing or of the
//! wrong kind left as it was, and what the old window's sliders may set.

use serde_json::json;
use sf_spacemouse::settings::Settings;

#[test]
fn settings_are_written_and_read_back_as_they_were() {
    let s = Settings {
        enabled: false,
        sensitivity: 1.7,
        deadzone: 0.2,
        pan_speed: 0.5,
        zoom_speed: 2.5,
        rotate_speed: 0.1,
        dominant_axis: true,
        invert: [true, false, true, false, true, false],
    };
    let mut back = Settings::default();
    back.load(&s.to_json());
    assert_eq!(back, s);
}

#[test]
fn what_is_missing_or_of_the_wrong_kind_stays_as_it_was() {
    let mut s = Settings {
        pan_speed: 2.0,
        ..Settings::default()
    };
    s.load(&json!({"zoom_speed": "fast", "deadzone": 0.3, "invert": {"tx": true, "nothing": true, "rz": "yes"}, "enabled": 0}));
    assert_eq!(s.pan_speed, 2.0, "not mentioned");
    assert_eq!(s.zoom_speed, 1.0, "a string is no speed");
    assert_eq!(s.deadzone, 0.3);
    assert!(
        s.invert[0] && s.invert[5],
        "tx and rz (any non-empty string is yes, as Python has it)"
    );
    assert!(!s.enabled, "0 is no");
    // not an object at all
    let mut t = Settings::default();
    t.load(&json!([1, 2, 3]));
    assert_eq!(t, Settings::default());
}

#[test]
fn the_defaults_are_the_old_ones() {
    let s = Settings::default();
    assert!(s.enabled && !s.dominant_axis);
    assert_eq!(
        (
            s.sensitivity,
            s.deadzone,
            s.pan_speed,
            s.zoom_speed,
            s.rotate_speed
        ),
        (1.0, 0.06, 1.0, 1.0, 1.0)
    );
    assert_eq!(s.invert, [false; 6]);
}

#[test]
fn a_frame_inside_the_dead_zone_is_nothing_and_past_it_starts_from_zero_and_is_squared() {
    let s = Settings::default();
    assert_eq!(s.shaped(&[0.05, 0.0, 0.0, 0.0, 0.0, 0.0]), [0.0; 6]);
    // just past the dead zone: nearly nothing
    let tiny = s.shaped(&[0.0601, 0.0, 0.0, 0.0, 0.0, 0.0])[0];
    assert!(tiny > 0.0 && tiny < 1e-6, "{tiny}");
    // half way between the dead zone and full: a quarter
    let half = s.shaped(&[0.06 + 0.47, 0.0, 0.0, 0.0, 0.0, 0.0])[0];
    assert!((half - 0.25).abs() < 1e-12, "{half}");
    // beyond full is full; negative is the mirror
    assert_eq!(s.shaped(&[9.0, -9.0, 0.0, 0.0, 0.0, 0.0])[..2], [1.0, -1.0]);
}

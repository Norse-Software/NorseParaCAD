#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The arithmetic of the timeline, with the expected numbers worked out here by hand (not read
//! from the code under test).

use sf_anim::model::*;

fn n(v: f64) -> KeyValue {
    KeyValue::Number(v)
}

fn key(time: f64, v: f64, easing: Easing) -> Key {
    Key {
        time,
        value: n(v),
        easing,
    }
}

fn num(v: Option<KeyValue>) -> f64 {
    match v.unwrap() {
        KeyValue::Number(x) => x,
        other => panic!("not a number: {other:?}"),
    }
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

fn param(name: &str) -> Target {
    Target::Parameter {
        name: name.to_owned(),
    }
}

#[test]
fn every_easing_follows_its_formula_at_the_quarter_points() {
    let us = [0.0, 0.25, 0.5, 0.75, 1.0];
    // worked out by hand
    let table: [(Easing, [f64; 5]); 5] = [
        (Easing::Linear, [0.0, 0.25, 0.5, 0.75, 1.0]),
        // u squared: 0, 1/16, 1/4, 9/16, 1
        (Easing::EaseIn, [0.0, 0.0625, 0.25, 0.5625, 1.0]),
        // 1 - (1-u)^2: 0, 7/16, 3/4, 15/16, 1
        (Easing::EaseOut, [0.0, 0.4375, 0.75, 0.9375, 1.0]),
        // 2u^2 below the middle, 1 - 2(1-u)^2 above: 0, 1/8, 1/2, 7/8, 1
        (Easing::EaseInOut, [0.0, 0.125, 0.5, 0.875, 1.0]),
        (Easing::Step, [0.0, 0.0, 0.0, 0.0, 1.0]),
    ];
    for (e, want) in table {
        for (u, w) in us.iter().zip(want) {
            close(e.apply(*u), w);
        }
    }
}

#[test]
fn easings_are_pinned_at_the_ends_and_do_not_leave_the_range() {
    for e in [
        Easing::Linear,
        Easing::EaseIn,
        Easing::EaseOut,
        Easing::EaseInOut,
        Easing::Step,
    ] {
        close(e.apply(0.0), 0.0);
        close(e.apply(1.0), 1.0);
        close(e.apply(-3.0), 0.0);
        close(e.apply(7.0), 1.0);
        let mut last = 0.0;
        for k in 0..=100 {
            let v = e.apply(f64::from(k) / 100.0);
            assert!((0.0..=1.0).contains(&v));
            assert!(v >= last - 1e-12, "{e:?} goes backwards at {k}");
            last = v;
        }
    }
}

#[test]
fn a_track_between_two_keys_is_the_eased_mix_and_holds_outside() {
    // 10 at 1 s, 50 at 3 s, the easing of the first key shapes the stretch
    for (e, shaped) in [
        (Easing::Linear, [0.0, 0.25, 0.5, 0.75, 1.0]),
        (Easing::EaseIn, [0.0, 0.0625, 0.25, 0.5625, 1.0]),
        (Easing::EaseOut, [0.0, 0.4375, 0.75, 0.9375, 1.0]),
        (Easing::EaseInOut, [0.0, 0.125, 0.5, 0.875, 1.0]),
        (Easing::Step, [0.0, 0.0, 0.0, 0.0, 1.0]),
    ] {
        let tr = Track {
            options: Default::default(),
            target: param("w"),
            keys: vec![key(1.0, 10.0, e), key(3.0, 50.0, Easing::Linear)],
        };
        for (k, s) in shaped.iter().enumerate() {
            let t = 1.0 + 2.0 * (k as f64) / 4.0;
            close(num(tr.sample(t)), 10.0 + 40.0 * s);
        }
        // hold before the first and after the last key
        close(num(tr.sample(0.0)), 10.0);
        close(num(tr.sample(0.999)), 10.0);
        close(num(tr.sample(3.001)), 50.0);
        close(num(tr.sample(100.0)), 50.0);
    }
}

#[test]
fn a_track_with_three_keys_uses_the_easing_of_the_key_each_stretch_starts_at() {
    let tr = Track {
        options: Default::default(),
        target: param("w"),
        keys: vec![
            key(0.0, 0.0, Easing::EaseIn),
            key(2.0, 8.0, Easing::EaseOut),
            key(6.0, 0.0, Easing::Linear),
        ],
    };
    // first stretch: 8 * u^2 with u = t/2
    close(num(tr.sample(1.0)), 8.0 * 0.25);
    close(num(tr.sample(0.5)), 8.0 * 0.0625);
    // exactly on a key it is that key's value
    close(num(tr.sample(2.0)), 8.0);
    // second stretch: 8 * (1 - 2*(1 - u)^... ) no: ease_out 1 - (1-u)^2 of the way down to 0
    // u = 1/4 at t = 3: shaped 7/16, so 8 - 8 * 7/16
    close(num(tr.sample(3.0)), 8.0 - 8.0 * 0.4375);
    close(num(tr.sample(6.0)), 0.0);
}

#[test]
fn step_keeps_the_old_value_until_the_next_key() {
    let tr = Track {
        options: Default::default(),
        target: param("w"),
        keys: vec![
            key(0.0, 3.0, Easing::Step),
            key(1.0, 9.0, Easing::Step),
            key(2.0, 4.0, Easing::Linear),
        ],
    };
    close(num(tr.sample(0.999999)), 3.0);
    close(num(tr.sample(1.0)), 9.0);
    close(num(tr.sample(1.999999)), 9.0);
    close(num(tr.sample(2.0)), 4.0);
}

#[test]
fn a_track_with_one_key_is_that_value_always() {
    let tr = Track {
        options: Default::default(),
        target: param("w"),
        keys: vec![key(2.0, 7.0, Easing::Linear)],
    };
    for t in [0.0, 2.0, 5.0] {
        close(num(tr.sample(t)), 7.0);
    }
    let none = Track {
        options: Default::default(),
        target: param("w"),
        keys: vec![],
    };
    assert!(none.sample(1.0).is_none());
}

fn cam(eye: [f64; 3], up: [f64; 3], fov: Option<f64>, ortho: Option<f64>) -> CameraValue {
    CameraValue::new(eye, [0.0, 0.0, 0.0], Some(up), fov, ortho).unwrap()
}

#[test]
fn a_camera_moves_in_straight_lines_with_the_easing_and_up_stays_a_unit_vector() {
    let a = cam([100.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some(30.0), None);
    let b = cam([0.0, 100.0, 50.0], [0.0, 1.0, 1.0], Some(50.0), None);
    // `up` is made a unit vector when the camera is made
    assert!((length(b.up) - 1.0).abs() < 1e-12);
    assert!((b.up[1] - (0.5_f64).sqrt()).abs() < 1e-12);
    let tr = Track {
        options: Default::default(),
        target: Target::Camera,
        keys: vec![
            Key {
                time: 0.0,
                value: KeyValue::Camera(a),
                easing: Easing::EaseIn,
            },
            Key {
                time: 4.0,
                value: KeyValue::Camera(b),
                easing: Easing::Linear,
            },
        ],
    };
    for (k, shaped) in [0.0, 0.0625, 0.25, 0.5625, 1.0].iter().enumerate() {
        let t = k as f64;
        let KeyValue::Camera(c) = tr.sample(t).unwrap() else {
            panic!()
        };
        close(c.eye[0], 100.0 * (1.0 - shaped));
        close(c.eye[1], 100.0 * shaped);
        close(c.eye[2], 50.0 * shaped);
        close(c.fov_deg.unwrap(), 30.0 + 20.0 * shaped);
        assert!(c.ortho_height.is_none());
        assert!((length(c.up) - 1.0).abs() < 1e-12, "up {:?} at {t}", c.up);
    }
    // the half way up is the mean of the two unit vectors, made unit again
    let KeyValue::Camera(mid) = Track {
        options: Default::default(),
        target: Target::Camera,
        keys: vec![
            Key {
                time: 0.0,
                value: KeyValue::Camera(a),
                easing: Easing::Linear,
            },
            Key {
                time: 1.0,
                value: KeyValue::Camera(b),
                easing: Easing::Linear,
            },
        ],
    }
    .sample(0.5)
    .unwrap() else {
        panic!()
    };
    let s = 0.5_f64.sqrt();
    let want = [0.0, s / 2.0, (1.0 + s) / 2.0];
    let l = length(want);
    for (got, w) in mid.up.iter().zip(want) {
        close(*got, w / l);
    }
}

#[test]
fn opposite_ups_do_not_make_a_zero_vector() {
    let a = cam([100.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some(30.0), None);
    let b = cam([100.0, 0.0, 0.0], [0.0, 0.0, -1.0], Some(30.0), None);
    let m = a.mix(&b, 0.5);
    assert!((length(m.up) - 1.0).abs() < 1e-12);
}

#[test]
fn camera_input_is_checked() {
    let z = Some([0.0, 0.0, 1.0]);
    let ok = |eye, target, up, f, o| CameraValue::new(eye, target, up, f, o);
    assert!(ok([1.0, 0.0, 0.0], [0.0; 3], z, Some(35.0), None).is_ok());
    // no fov and no height: 35 degrees
    assert_eq!(
        ok([1.0, 0.0, 0.0], [0.0; 3], None, None, None)
            .unwrap()
            .fov_deg,
        Some(35.0)
    );
    assert!(ok([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], z, None, None).is_err());
    assert!(ok([1.0, 0.0, 0.0], [0.0; 3], Some([0.0; 3]), None, None).is_err());
    assert!(
        ok([0.0, 0.0, 5.0], [0.0; 3], z, None, None).is_err(),
        "up along the line of sight"
    );
    assert!(
        ok(
            [0.0, 0.0, 5.0],
            [0.0; 3],
            Some([0.0, 0.0, -2.0]),
            None,
            None
        )
        .is_err()
    );
    assert!(ok([1.0, 0.0, 0.0], [0.0; 3], z, Some(35.0), Some(10.0)).is_err());
    assert!(ok([1.0, 0.0, 0.0], [0.0; 3], z, Some(0.5), None).is_err());
    assert!(ok([1.0, 0.0, 0.0], [0.0; 3], z, Some(170.0), None).is_err());
    assert!(ok([1.0, 0.0, 0.0], [0.0; 3], z, None, Some(0.0)).is_err());
    assert!(ok([1.0, f64::NAN, 0.0], [0.0; 3], z, None, None).is_err());
}

#[test]
fn a_camera_track_does_not_mix_perspective_and_parallel_keys() {
    let mut a = Animation::new("a", 30, 4.0).unwrap();
    let p = cam([100.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some(30.0), None);
    let o = cam([100.0, 0.0, 0.0], [0.0, 0.0, 1.0], None, Some(50.0));
    let k = |time, c| Key {
        time,
        value: KeyValue::Camera(c),
        easing: Easing::Linear,
    };
    a.set_key(&Target::Camera, k(0.0, p)).unwrap();
    let e = a.set_key(&Target::Camera, k(1.0, o)).unwrap_err();
    assert!(e.contains("perspective"), "{e}");
    // replacing the only key of the other kind is fine
    a.set_key(&Target::Camera, k(0.0, o)).unwrap();
}

#[test]
fn frames_are_counted_from_one_and_include_both_ends() {
    let a = Animation::new("a", 30, 2.0).unwrap();
    assert_eq!(a.frame_count(), 61);
    close(a.frame_time(1), 0.0);
    close(a.frame_time(31), 1.0);
    close(a.frame_time(61), 2.0);
    let b = Animation::new("b", 1, 4.0).unwrap();
    assert_eq!(b.frame_count(), 5);
    let c = Animation::new("c", 24, 0.5).unwrap();
    assert_eq!(c.frame_count(), 13);
    // a time never goes past the end, whatever the rounding
    let d = Animation::new("d", 7, 0.3).unwrap();
    // 0.3 s at 7 fps is 2.1 frames: 3 steps of 1/7 s cover it, the last frame is the end
    assert_eq!(d.frame_count(), 4);
    close(d.frame_time(d.frame_count()), 0.3);
    close(d.frame_time(3), 2.0 / 7.0);
}

#[test]
fn timing_limits() {
    assert!(Animation::new("a", 0, 1.0).is_err());
    assert!(Animation::new("a", 121, 1.0).is_err());
    assert!(Animation::new("a", 1, 1.0).is_ok());
    assert!(Animation::new("a", 120, 1.0).is_ok());
    assert!(Animation::new("a", 30, 0.0).is_err());
    assert!(Animation::new("a", 30, -1.0).is_err());
    assert!(Animation::new("a", 30, f64::NAN).is_err());
    assert!(Animation::new("a", 30, 3600.0).is_ok());
    assert!(Animation::new("a", 30, 3600.5).is_err());
    assert!(Animation::new("  ", 30, 1.0).is_err());
}

#[test]
fn keys_are_kept_sorted_one_per_time_and_inside_the_animation() {
    let mut a = Animation::new("a", 30, 4.0).unwrap();
    let t = param("w");
    assert!(!a.set_key(&t, key(3.0, 3.0, Easing::Linear)).unwrap());
    assert!(!a.set_key(&t, key(1.0, 1.0, Easing::Linear)).unwrap());
    assert!(!a.set_key(&t, key(2.0, 2.0, Easing::Linear)).unwrap());
    let times: Vec<f64> = a.track(&t).unwrap().keys.iter().map(|k| k.time).collect();
    assert_eq!(times, vec![1.0, 2.0, 3.0]);
    // the same time replaces
    assert!(a.set_key(&t, key(2.0, 99.0, Easing::Step)).unwrap());
    let ks = &a.track(&t).unwrap().keys;
    assert_eq!(ks.len(), 3);
    assert_eq!(ks[1].value, n(99.0));
    assert_eq!(ks[1].easing, Easing::Step);
    // the ends are allowed, past them is not
    assert!(a.set_key(&t, key(0.0, 0.0, Easing::Linear)).is_ok());
    assert!(a.set_key(&t, key(4.0, 4.0, Easing::Linear)).is_ok());
    assert!(a.set_key(&t, key(4.0001, 0.0, Easing::Linear)).is_err());
    assert!(a.set_key(&t, key(-0.001, 0.0, Easing::Linear)).is_err());
    assert!(a.set_key(&t, key(f64::NAN, 0.0, Easing::Linear)).is_err());
    assert!(
        a.set_key(&t, key(1.0, f64::INFINITY, Easing::Linear))
            .is_err()
    );
    assert_eq!(a.track(&t).unwrap().keys.len(), 5);
    assert!(a.validate().is_ok());
}

#[test]
fn numbers_are_kept_in_the_range_their_target_allows() {
    let mut a = Animation::new("a", 30, 4.0).unwrap();
    let layer = Target::SculptLayerWeight {
        sculpt: None,
        layer: "d".to_owned(),
    };
    let view = Target::Explode {
        name: "v".to_owned(),
    };
    for t in [&layer, &view] {
        assert!(a.set_key(t, key(0.0, 1.0, Easing::Linear)).is_ok());
        assert!(a.set_key(t, key(1.0, 0.0, Easing::Linear)).is_ok());
        assert!(a.set_key(t, key(2.0, 1.0001, Easing::Linear)).is_err());
        assert!(a.set_key(t, key(2.0, -0.0001, Easing::Linear)).is_err());
    }
    // a parameter and a joint take any number, and a camera needs a camera
    let j = Target::Joint {
        name: "h".to_owned(),
    };
    assert!(a.set_key(&j, key(0.0, -720.0, Easing::Linear)).is_ok());
    assert!(
        a.set_key(&param("w"), key(0.0, 1e6, Easing::Linear))
            .is_ok()
    );
    assert!(
        a.set_key(&Target::Camera, key(0.0, 1.0, Easing::Linear))
            .is_err()
    );
    let c = KeyValue::Camera(cam([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some(35.0), None));
    let e = a
        .set_key(
            &param("w"),
            Key {
                time: 1.0,
                value: c,
                easing: Easing::Linear,
            },
        )
        .unwrap_err();
    assert!(e.contains("number"), "{e}");
}

#[test]
fn removing_the_last_key_removes_the_track() {
    let mut a = Animation::new("a", 30, 4.0).unwrap();
    let t = param("w");
    a.set_key(&t, key(1.0, 1.0, Easing::Linear)).unwrap();
    a.set_key(&t, key(2.0, 2.0, Easing::Linear)).unwrap();
    assert!(a.remove_key(&t, 1.5).unwrap_err().contains("no key at 1.5"));
    a.remove_key(&t, 1.0).unwrap();
    assert_eq!(a.tracks.len(), 1);
    a.remove_key(&t, 2.0).unwrap();
    assert!(a.tracks.is_empty());
    assert!(a.remove_key(&t, 2.0).unwrap_err().contains("no track"));
    assert!(a.remove_track(&t).is_err());
    a.set_key(&t, key(1.0, 1.0, Easing::Linear)).unwrap();
    a.remove_track(&t).unwrap();
    assert!(a.tracks.is_empty());
}

#[test]
fn the_end_cannot_move_before_the_last_key() {
    let mut a = Animation::new("a", 30, 4.0).unwrap();
    a.set_key(&param("w"), key(3.0, 1.0, Easing::Linear))
        .unwrap();
    let e = a.set_timing(None, Some(2.0)).unwrap_err();
    assert!(e.contains("3"), "{e}");
    assert_eq!(a.duration, 4.0);
    a.set_timing(Some(60), Some(3.0)).unwrap();
    assert_eq!((a.fps, a.duration), (60, 3.0));
    assert!(a.set_timing(Some(0), None).is_err());
    assert_eq!(a.fps, 60);
    assert_eq!(a.last_key_time(), 3.0);
}

#[test]
fn evaluate_gives_every_track_and_validate_finds_damage() {
    let mut a = Animation::new("a", 30, 4.0).unwrap();
    a.set_key(&param("w"), key(0.0, 1.0, Easing::Linear))
        .unwrap();
    a.set_key(&param("w"), key(4.0, 5.0, Easing::Linear))
        .unwrap();
    a.set_key(&param("h"), key(2.0, 7.0, Easing::Linear))
        .unwrap();
    let v = a.evaluate(1.0);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0], (param("w"), n(2.0)));
    assert_eq!(v[1], (param("h"), n(7.0)));
    let json = serde_json::to_string(&a).unwrap();
    let back: Animation = serde_json::from_str(&json).unwrap();
    assert_eq!(back, a);

    let mut bad = a.clone();
    bad.tracks[0].keys[1].time = 0.0;
    assert!(bad.validate().unwrap_err().contains("same time"));
    let mut bad = a.clone();
    bad.tracks[0].keys.swap(0, 1);
    assert!(bad.validate().is_err());
    let mut bad = a.clone();
    bad.tracks.push(bad.tracks[0].clone());
    assert!(bad.validate().unwrap_err().contains("two tracks"));
    let mut bad = a.clone();
    bad.tracks[1].keys.clear();
    assert!(bad.validate().unwrap_err().contains("without keys"));
    let mut bad = a.clone();
    bad.tracks[0].keys[1].time = 9.0;
    assert!(bad.validate().unwrap_err().contains("outside"));
    let mut bad = a.clone();
    bad.fps = 0;
    assert!(bad.validate().is_err());
}

#[test]
fn targets_have_a_readable_json_form() {
    let t: Target = serde_json::from_str(r#"{"kind":"camera"}"#).unwrap();
    assert_eq!(t, Target::Camera);
    let t: Target = serde_json::from_str(r#"{"kind":"sculpt_layer_weight","layer":"d"}"#).unwrap();
    assert_eq!(
        t,
        Target::SculptLayerWeight {
            sculpt: None,
            layer: "d".to_owned()
        }
    );
    assert!(serde_json::from_str::<Target>(r#"{"kind":"light"}"#).is_err());
    assert!(serde_json::from_str::<Target>(r#"{"kind":"parameter"}"#).is_err());
    assert_eq!(param("w").describe(), "parameter `w`");
}

fn orbit_track(path_a: sf_anim::model::CameraPath) -> Track {
    // eyes 100 from the origin, a quarter turn apart round Z
    let mut a = cam([100.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some(30.0), None);
    a.path = path_a;
    let b = cam([0.0, 100.0, 0.0], [0.0, 0.0, 1.0], Some(30.0), None);
    Track {
        options: Default::default(),
        target: Target::Camera,
        keys: vec![
            Key {
                time: 0.0,
                value: KeyValue::Camera(a),
                easing: Easing::Linear,
            },
            Key {
                time: 2.0,
                value: KeyValue::Camera(b),
                easing: Easing::Linear,
            },
        ],
    }
}

#[test]
fn an_orbit_camera_stays_on_the_circle_and_a_straight_one_cuts_across() {
    use sf_anim::model::CameraPath;
    let orbit = orbit_track(CameraPath::Orbit);
    for (t, deg) in [
        (0.0_f64, 0.0_f64),
        (0.5, 22.5),
        (1.0, 45.0),
        (1.5, 67.5),
        (2.0, 90.0),
    ] {
        let KeyValue::Camera(c) = orbit.sample(t).unwrap() else {
            panic!()
        };
        let a = deg.to_radians();
        close(c.eye[0], 100.0 * a.cos());
        close(c.eye[1], 100.0 * a.sin());
        close(c.eye[2], 0.0);
        close(length(c.eye), 100.0);
    }
    // the straight line's half way is 100 * cos 45 = 70.7 from the target
    let KeyValue::Camera(m) = orbit_track(CameraPath::Straight).sample(1.0).unwrap() else {
        panic!()
    };
    close(length(m.eye), 100.0 * 0.5_f64.sqrt());
}

#[test]
fn an_orbit_changes_the_distance_steadily_and_opposite_eyes_fall_back_to_a_line() {
    use sf_anim::model::{CameraPath, orbit_offset};
    // 100 out to 200 out over a quarter turn: the distance is the mean at the half
    let o = orbit_offset([100.0, 0.0, 0.0], [0.0, 200.0, 0.0], 0.5);
    close(length(o), 150.0);
    close(o[0], 150.0 * 45.0_f64.to_radians().cos());
    // opposite directions have no one great circle: the straight line, no NaN
    let o = orbit_offset([100.0, 0.0, 0.0], [-100.0, 0.0, 0.0], 0.25);
    close(o[0], 50.0);
    assert!(o.iter().all(|x| x.is_finite()));
    // the path is stored on the key and survives a round trip; straight is not written
    let mut c = cam([100.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some(30.0), None);
    assert!(!serde_json::to_string(&c).unwrap().contains("path"));
    c.path = CameraPath::Orbit;
    let back: sf_anim::model::CameraValue =
        serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!(back.path, CameraPath::Orbit);
}

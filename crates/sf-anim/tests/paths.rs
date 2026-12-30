#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 7, agent 7.1: smooth curves (Catmull-Rom / cubic Hermite), constant speed along a path,
//! component tracks (place, shown, opacity), named cameras with cuts, key editing and the
//! timeline model, all against numbers worked out by hand.

use sf_anim::model::*;
use sf_anim::timeline::{Group, Timeline};

fn key(time: f64, v: f64, easing: Easing) -> Key {
    Key {
        time,
        value: KeyValue::Number(v),
        easing,
    }
}

fn num(v: Option<KeyValue>) -> f64 {
    match v.unwrap() {
        KeyValue::Number(x) => x,
        other => panic!("not a number: {other:?}"),
    }
}

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} != {b} (tolerance {tol})");
}

fn param(name: &str) -> Target {
    Target::Parameter {
        name: name.to_owned(),
    }
}

fn smooth_track(target: Target, keys: Vec<Key>) -> Track {
    Track {
        target,
        keys,
        options: TrackOptions {
            smooth: true,
            constant_speed: false,
        },
    }
}

/// The uniform Catmull-Rom spline through P0..P3 between P1 and P2, the textbook matrix form:
/// 0.5 (2 P1 + (P2 - P0) s + (2 P0 - 5 P1 + 4 P2 - P3) s^2 + (-P0 + 3 P1 - 3 P2 + P3) s^3).
fn catmull_rom(p: [f64; 4], s: f64) -> f64 {
    0.5 * (2.0 * p[1]
        + (p[2] - p[0]) * s
        + (2.0 * p[0] - 5.0 * p[1] + 4.0 * p[2] - p[3]) * s * s
        + (-p[0] + 3.0 * p[1] - 3.0 * p[2] + p[3]) * s * s * s)
}

#[test]
fn a_smooth_track_with_even_keys_is_the_catmull_rom_spline() {
    let p = [0.0, 10.0, 20.0, 50.0];
    let tr = smooth_track(
        param("w"),
        (0..4)
            .map(|k| key(k as f64, p[k], Easing::Linear))
            .collect(),
    );
    // by hand: s = 0.5 gives 0.5 (20 + 10 - 5 + 2.5) = 13.75, s = 0.25 gives 12.03125
    close(num(tr.sample(1.5)), 13.75, 1e-12);
    close(num(tr.sample(1.25)), 12.031_25, 1e-12);
    for k in 0..=20 {
        let s = f64::from(k) / 20.0;
        close(num(tr.sample(1.0 + s)), catmull_rom(p, s), 1e-12);
    }
    // the keys themselves are passed through exactly
    for (k, want) in p.iter().enumerate() {
        close(num(tr.sample(k as f64)), *want, 0.0);
    }
    // the same track not smooth is the straight line (15 half way)
    let straight = Track {
        options: TrackOptions::default(),
        ..tr.clone()
    };
    close(num(straight.sample(1.5)), 15.0, 1e-12);
}

#[test]
fn the_end_slopes_and_uneven_times_follow_the_hermite_formula() {
    // first stretch, keys 0, 10, 40 at 0, 1, 2: m0 = 10, m1 = (40 - 0) / 2 = 20, h = 1;
    // at s = 0.5: h10 = 0.125, h01 = 0.5, h11 = -0.125: 1.25 + 5 - 2.5 = 3.75
    let tr = smooth_track(
        param("w"),
        vec![
            key(0.0, 0.0, Easing::Linear),
            key(1.0, 10.0, Easing::Linear),
            key(2.0, 40.0, Easing::Linear),
        ],
    );
    close(num(tr.sample(0.5)), 3.75, 1e-12);
    // last stretch: m1 = 20, m2 = (40 - 10) / 1 = 30: 0.5*10 + 0.125*20 + 0.5*40 - 0.125*30
    close(num(tr.sample(1.5)), 5.0 + 2.5 + 20.0 - 3.75, 1e-12);
    // uneven: 0 at 0, 10 at 1, 20 at 3; the stretch 1..3 at t = 2 (s = 0.5, h = 2):
    // m1 = 20/3, m2 = 10/2 = 5: 5 + 0.125*2*20/3 + 10 - 0.125*2*5
    let tr = smooth_track(
        param("w"),
        vec![
            key(0.0, 0.0, Easing::Linear),
            key(1.0, 10.0, Easing::Linear),
            key(3.0, 20.0, Easing::Linear),
        ],
    );
    close(
        num(tr.sample(2.0)),
        5.0 + 0.25 * 20.0 / 3.0 + 10.0 - 1.25,
        1e-12,
    );
    close(hermite(0.0, 10.0, 10.0, 20.0, 1.0, 0.5), 3.75, 1e-12);
}

#[test]
fn the_easing_still_shapes_time_on_a_smooth_curve() {
    let p = [0.0, 10.0, 20.0, 50.0];
    let mut keys: Vec<Key> = (0..4)
        .map(|k| key(k as f64, p[k], Easing::Linear))
        .collect();
    keys[1].easing = Easing::EaseIn;
    let tr = smooth_track(param("w"), keys);
    // u = 0.5, ease_in gives s = 0.25: the spline at a quarter
    close(num(tr.sample(1.5)), catmull_rom(p, 0.25), 1e-12);
    close(num(tr.sample(1.5)), 12.031_25, 1e-12);
}

#[test]
fn a_curve_that_overshoots_is_held_at_the_limit_of_its_target() {
    // 0 at 0, 4 at 1, 4 at 10: on 1..10 the slope at 1 is (4 - 0)/10 = 0.4 and at 10 it is 0,
    // h = 9, so at s = 1/3: 4 + h10(1/3) * 9 * 0.4 = 4 + (4/27) * 3.6 = 4.5333...
    let keys = vec![
        key(0.0, 0.0, Easing::Linear),
        key(1.0, 4.0, Easing::Linear),
        key(10.0, 4.0, Easing::Linear),
    ];
    let free = smooth_track(param("w"), keys.clone());
    close(num(free.sample(4.0)), 4.0 + 4.0 / 27.0 * 3.6, 1e-12);
    // exposure may not pass 4 stops
    let exposure = smooth_track(Target::Exposure, keys);
    close(num(exposure.sample(4.0)), 4.0, 0.0);
}

fn cam(eye: [f64; 3], target: [f64; 3]) -> KeyValue {
    KeyValue::Camera(CameraValue::new(eye, target, None, Some(40.0), None).unwrap())
}

fn eye(v: Option<KeyValue>) -> [f64; 3] {
    match v.unwrap() {
        KeyValue::Camera(c) => c.eye,
        other => panic!("not a camera: {other:?}"),
    }
}

fn camera_track(keys: Vec<(f64, KeyValue, Easing)>, smooth: bool, constant_speed: bool) -> Track {
    Track {
        target: Target::Camera,
        keys: keys
            .into_iter()
            .map(|(time, value, easing)| Key {
                time,
                value,
                easing,
            })
            .collect(),
        options: TrackOptions {
            smooth,
            constant_speed,
        },
    }
}

#[test]
fn constant_speed_spreads_a_straight_path_evenly_over_the_time() {
    // the eye goes 30 mm in the first second and 10 in the second: 40 mm in 2 s, so at a
    // steady 20 mm/s it is at 10 after half a second (without: 15) and at 20 after one second
    let keys = || {
        vec![
            (0.0, cam([0.0, 0.0, 0.0], [0.0, 100.0, 0.0]), Easing::Linear),
            (
                1.0,
                cam([30.0, 0.0, 0.0], [0.0, 100.0, 30.0]),
                Easing::Linear,
            ),
            (
                2.0,
                cam([40.0, 0.0, 0.0], [0.0, 100.0, 30.0]),
                Easing::Linear,
            ),
        ]
    };
    let timed = camera_track(keys(), false, false);
    close(eye(timed.sample(0.5))[0], 15.0, 1e-12);
    let steady = camera_track(keys(), false, true);
    for (t, x) in [(0.5, 10.0), (1.0, 20.0), (1.5, 30.0), (1.75, 35.0)] {
        close(eye(steady.sample(t))[0], x, 1e-9);
    }
    // the target follows the same place on the path: at x = 10 the first stretch is a third
    // done, so the target is a third of the way up, z = 10
    let KeyValue::Camera(c) = steady.sample(0.5).unwrap() else {
        panic!()
    };
    close(c.target[2], 10.0, 1e-9);
    // the first key's easing shapes the whole run: ease_in at u = 0.5 is 0.25 of 40 mm
    let mut eased = keys();
    eased[0].2 = Easing::EaseIn;
    let eased = camera_track(eased, false, true);
    close(eye(eased.sample(1.0))[0], 10.0, 1e-9);
    // and the ends are the keys
    assert_eq!(eye(steady.sample(0.0)), [0.0, 0.0, 0.0]);
    assert_eq!(eye(steady.sample(2.0)), [40.0, 0.0, 0.0]);
}

#[test]
fn constant_speed_on_a_smooth_or_orbiting_path_moves_equal_lengths_in_equal_times() {
    let keys = vec![
        (0.0, cam([0.0, 0.0, 0.0], [0.0, 100.0, 0.0]), Easing::Linear),
        (
            0.5,
            cam([50.0, 40.0, 0.0], [0.0, 100.0, 0.0]),
            Easing::Linear,
        ),
        (
            3.0,
            cam([60.0, -20.0, 10.0], [0.0, 100.0, 0.0]),
            Easing::Linear,
        ),
    ];
    let tr = camera_track(keys, true, true);
    // the length of the path in each hundredth of a second, measured in ten pieces so that a
    // bend does not shorten it
    let steps: Vec<f64> = (0..300)
        .map(|k| {
            (0..10)
                .map(|j| {
                    let t = f64::from(k) * 0.01 + f64::from(j) * 0.001;
                    let (a, b) = (eye(tr.sample(t)), eye(tr.sample(t + 0.001)));
                    length([b[0] - a[0], b[1] - a[1], b[2] - a[2]])
                })
                .sum::<f64>()
        })
        .collect();
    let mean = steps.iter().sum::<f64>() / steps.len() as f64;
    for (k, s) in steps.iter().enumerate() {
        assert!(
            (s - mean).abs() < 0.01 * mean,
            "step {k}: {s} against {mean}"
        );
    }
    // an orbit: a quarter turn in 1 s, a second quarter in 2 s; at a steady speed the half
    // circle takes 3 s, so at 1.5 s the eye is at 90 degrees: (0, 100, 0)
    let mut a = CameraValue::new([100.0, 0.0, 0.0], [0.0; 3], None, Some(40.0), None).unwrap();
    a.path = CameraPath::Orbit;
    let mut b = CameraValue::new([0.0, 100.0, 0.0], [0.0; 3], None, Some(40.0), None).unwrap();
    b.path = CameraPath::Orbit;
    let c = CameraValue::new([-100.0, 0.0, 0.0], [0.0; 3], None, Some(40.0), None).unwrap();
    let orbit = camera_track(
        vec![
            (0.0, KeyValue::Camera(a), Easing::Linear),
            (1.0, KeyValue::Camera(b), Easing::Linear),
            (3.0, KeyValue::Camera(c), Easing::Linear),
        ],
        false,
        true,
    );
    let e = eye(orbit.sample(1.5));
    close(e[0], 0.0, 1e-3);
    close(e[1], 100.0, 1e-3);
    // at 0.75 s it is 45 degrees round
    let e = eye(orbit.sample(0.75));
    let h = 100.0 / 2f64.sqrt();
    close(e[0], h, 1e-3);
    close(e[1], h, 1e-3);
}

fn place(position: [f64; 3], angle_deg: f64) -> KeyValue {
    KeyValue::Place(PlaceValue {
        position,
        axis: [0.0, 0.0, 1.0],
        angle_deg,
    })
}

#[test]
fn a_component_moves_in_a_line_and_turns_the_shortest_way() {
    let target = Target::ComponentPlace {
        name: "b:1".to_owned(),
    };
    let mut a = Animation::new("a", 10, 2.0).unwrap();
    a.set_key(
        &target,
        Key {
            time: 0.0,
            value: place([0.0, 0.0, 0.0], 0.0),
            easing: Easing::Linear,
        },
    )
    .unwrap();
    a.set_key(
        &target,
        Key {
            time: 2.0,
            value: place([100.0, 0.0, 20.0], 90.0),
            easing: Easing::Linear,
        },
    )
    .unwrap();
    let Some(KeyValue::Place(p)) = a.track(&target).unwrap().sample(1.0) else {
        panic!()
    };
    assert_eq!(p.position, [50.0, 0.0, 10.0]);
    close(p.angle_deg, 45.0, 1e-9);
    close(p.axis[2], 1.0, 1e-12);
    // 170 to 190 degrees (written -170) goes through 180, not back through 0
    let q = PlaceValue {
        position: [0.0; 3],
        axis: [0.0, 0.0, 1.0],
        angle_deg: 170.0,
    }
    .mix(
        &PlaceValue {
            position: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            angle_deg: -170.0,
        },
        0.5,
    );
    close(q.angle_deg, 180.0, 1e-9);
    close(q.axis[2].abs(), 1.0, 1e-12);
    // a quaternion and back is the same turn
    let (ax, ang) = axis_angle(quaternion([0.0, 2.0, 0.0], 30.0));
    close(ang, 30.0, 1e-12);
    close(ax[1], 1.0, 1e-12);
    // the JSON of a place is told from a lamp by the missing strength
    let v: KeyValue = serde_json::from_str(r#"{"position": [1, 2, 3], "angle_deg": 10}"#).unwrap();
    assert!(matches!(v, KeyValue::Place(p) if p.axis == [0.0, 0.0, 1.0] && p.angle_deg == 10.0));
    let v: KeyValue = serde_json::from_str(r#"{"position": [1, 2, 3], "strength": 4}"#).unwrap();
    assert!(matches!(v, KeyValue::Point(_)));
}

#[test]
fn a_shown_track_jumps_at_the_next_key_whatever_the_easing() {
    let shown = Target::ComponentVisible {
        name: "a:1".to_owned(),
    };
    let mut a = Animation::new("a", 10, 4.0).unwrap();
    a.set_key(&shown, key(0.0, 1.0, Easing::Linear)).unwrap();
    a.set_key(&shown, key(2.0, 0.0, Easing::EaseInOut)).unwrap();
    a.set_key(&shown, key(3.0, 1.0, Easing::Linear)).unwrap();
    let tr = a.track(&shown).unwrap();
    close(num(tr.sample(1.999)), 1.0, 0.0);
    close(num(tr.sample(2.0)), 0.0, 0.0);
    close(num(tr.sample(2.5)), 0.0, 0.0);
    close(num(tr.sample(3.0)), 1.0, 0.0);
    // half shown is not a thing, and neither is a smooth curve for it
    assert!(a.set_key(&shown, key(1.0, 0.5, Easing::Linear)).is_err());
    assert!(a.set_track_options(&shown, Some(true), None).is_err());
    // opacity has the range of assembly.transparency
    let opacity = Target::ComponentOpacity {
        name: "a:1".to_owned(),
    };
    assert!(a.set_key(&opacity, key(0.0, 0.01, Easing::Linear)).is_err());
    a.set_key(&opacity, key(0.0, 0.05, Easing::Linear)).unwrap();
    // constant speed only for what travels
    let err = a.set_track_options(&opacity, None, Some(true)).unwrap_err();
    assert!(err.contains("Constant speed"), "{err}");
}

fn camera_key(t: f64, x: f64) -> Key {
    Key {
        time: t,
        value: cam([x, -100.0, 0.0], [x, 0.0, 0.0]),
        easing: Easing::Linear,
    }
}

fn crane() -> Target {
    Target::NamedCamera {
        name: "Crane".to_owned(),
    }
}

#[test]
fn cuts_choose_the_camera_of_the_pictures() {
    let mut a = Animation::new("a", 10, 5.0).unwrap();
    assert!(a.active_camera(0.0).is_none());
    // only a named camera: it is the one
    a.set_key(&crane(), camera_key(0.0, 7.0)).unwrap();
    assert_eq!(a.active_camera(2.0), Some(crane()));
    // a main camera comes first without cuts
    a.set_key(&Target::Camera, camera_key(0.0, 1.0)).unwrap();
    assert_eq!(a.active_camera(2.0), Some(Target::Camera));
    // cut to the crane at 1 s and back at 3 s
    assert!(!a.set_cut(1.0, Some("Crane")).unwrap());
    assert!(!a.set_cut(3.0, None).unwrap());
    for (t, want) in [
        (0.5, Target::Camera),
        (1.0, crane()),
        (2.9, crane()),
        (3.0, Target::Camera),
        (5.0, Target::Camera),
    ] {
        assert_eq!(a.active_camera(t), Some(want.clone()), "t = {t}");
    }
    let (_, c) = a.camera_at(2.0).unwrap();
    assert_eq!(c.eye[0], 7.0);
    // a cut to a camera that is not there, or outside the time, is refused
    assert!(a.set_cut(2.0, Some("Dolly")).unwrap_err().contains("Crane"));
    assert!(a.set_cut(6.0, None).is_err());
    // the end cannot go before the last cut
    assert!(a.set_timing(None, Some(2.0)).is_err());
    // the timeline knows the stretches
    let tl = Timeline::of(&a);
    let spans: Vec<(f64, f64, Option<String>)> = tl
        .camera_spans
        .iter()
        .map(|s| (s.from, s.to, s.camera.clone()))
        .collect();
    assert_eq!(
        spans,
        vec![
            (0.0, 1.0, None),
            (1.0, 3.0, Some("Crane".to_owned())),
            (3.0, 5.0, None)
        ]
    );
    // renaming carries the cuts; removing the camera removes its cuts
    a.rename_camera("Crane", "Jib").unwrap();
    assert_eq!(a.cuts[0].camera.as_deref(), Some("Jib"));
    assert!(a.validate().is_ok());
    let jib = Target::NamedCamera {
        name: "Jib".to_owned(),
    };
    assert_eq!(a.remove_track(&jib).unwrap(), 1);
    assert_eq!(a.cuts.len(), 1);
    assert!(a.validate().is_ok());
    // a stored animation with a cut to nothing is damage
    a.cuts.push(Cut {
        time: 4.0,
        camera: Some("Gone".to_owned()),
    });
    assert!(a.validate().unwrap_err().contains("no track"));
}

#[test]
fn keys_are_copied_shifted_eased_and_removed_together_or_not_at_all() {
    let mut a = Animation::new("a", 10, 5.0).unwrap();
    let w = param("w");
    a.set_key(&w, key(0.0, 1.0, Easing::Linear)).unwrap();
    a.set_key(&w, key(2.0, 3.0, Easing::Linear)).unwrap();
    a.set_key(&Target::Camera, camera_key(1.0, 0.0)).unwrap();
    // copy onto a free time, then onto a taken one (refused, then with replace)
    assert!(!a.copy_key(&w, 0.0, None, 4.0, false).unwrap());
    assert!(a.copy_key(&w, 0.0, None, 2.0, false).is_err());
    assert!(a.copy_key(&w, 0.0, None, 2.0, true).unwrap());
    assert_eq!(num(a.track(&w).unwrap().sample(2.0)), 1.0);
    // across tracks only where the value suits
    a.copy_key(&Target::Camera, 1.0, Some(&crane()), 3.0, false)
        .unwrap();
    assert!(
        a.copy_key(&w, 0.0, Some(&Target::Camera), 3.0, false)
            .is_err()
    );
    // easing
    a.set_easing(&w, 0.0, Easing::EaseIn).unwrap();
    assert_eq!(a.track(&w).unwrap().keys[0].easing, Easing::EaseIn);
    assert!(a.set_easing(&w, 0.5, Easing::Step).is_err());
    // shift two keys on two tracks by 0.5 s
    a.shift_keys(&[(w.clone(), 2.0), (Target::Camera, 1.0)], 0.5)
        .unwrap();
    let times: Vec<f64> = a.track(&w).unwrap().keys.iter().map(|k| k.time).collect();
    assert_eq!(times, vec![0.0, 2.5, 4.0]);
    assert_eq!(a.track(&Target::Camera).unwrap().keys[0].time, 1.5);
    // landing on a key that stays, or leaving the animation: nothing moves
    let before = a.clone();
    assert!(a.shift_keys(&[(w.clone(), 2.5)], 1.5).is_err());
    assert!(
        a.shift_keys(&[(w.clone(), 0.0), (w.clone(), 4.0)], 1.5)
            .is_err()
    );
    assert!(a.shift_keys(&[(w.clone(), 9.0)], 1.0).is_err());
    assert_eq!(a, before);
    // landing on the old time of a key that moves too is fine: 0 -> 2.5 and 2.5 -> 5.0
    a.shift_keys(&[(w.clone(), 0.0), (w.clone(), 2.5)], 2.5)
        .unwrap();
    let times: Vec<f64> = a.track(&w).unwrap().keys.iter().map(|k| k.time).collect();
    assert_eq!(times, vec![2.5, 4.0, 5.0]);
    let mut a = before;
    // remove two, one being a track's last: the track goes
    assert!(a.remove_keys(&[(w.clone(), 7.0)]).is_err());
    let gone = a
        .remove_keys(&[(Target::Camera, 1.5), (w.clone(), 4.0)])
        .unwrap();
    assert_eq!(gone, 1);
    assert!(a.track(&Target::Camera).is_none());
    assert_eq!(a.track(&w).unwrap().keys.len(), 2);
}

#[test]
fn the_timeline_groups_the_rows_and_gives_each_key_its_frame() {
    let mut a = Animation::new("intro", 24, 3.0).unwrap();
    a.set_key(&param("w"), key(0.5, 1.0, Easing::Linear))
        .unwrap();
    // 2.98 s is 71.52 frames from the start: nearer frame 73 than 72
    a.set_key(&param("w"), key(2.98, 2.0, Easing::Linear))
        .unwrap();
    a.set_key(&Target::Exposure, key(1.0, 0.0, Easing::Step))
        .unwrap();
    a.set_key(&crane(), camera_key(0.0, 1.0)).unwrap();
    a.set_key(
        &Target::ComponentVisible {
            name: "b:1".to_owned(),
        },
        key(2.0, 0.0, Easing::Linear),
    )
    .unwrap();
    a.set_key(&Target::Camera, camera_key(1.01, 1.0)).unwrap();
    a.set_track_options(&Target::Camera, Some(true), Some(true))
        .unwrap();
    let tl = Timeline::of(&a);
    assert_eq!(tl.frames, 73);
    let rows: Vec<(&str, Group)> = tl
        .rows
        .iter()
        .map(|r| (r.label.as_str(), r.group))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("Camera: Crane", Group::Camera),
            ("Camera", Group::Camera),
            ("Exposure", Group::Light),
            ("Shown: b:1", Group::Part),
            ("Parameter: w", Group::Parameter),
        ]
    );
    let titles: Vec<&str> = tl.groups.iter().map(|g| g.1).collect();
    assert_eq!(titles, vec!["Cameras", "Lights", "Parts", "Parameters"]);
    // 0.5 s at 24 fps is frame 13; 1.01 s is 24.24 frames from the start, nearest frame 25
    assert_eq!(tl.rows[4].keys[0].frame, 13);
    assert_eq!(tl.rows[1].keys[0].frame, 25);
    assert_eq!(tl.rows[4].keys[1].frame, 73);
    assert!(tl.rows[1].options.smooth && tl.rows[1].options.constant_speed);
    assert_eq!(tl.rows[2].keys[0].easing, Easing::Step);
    // the JSON a window reads
    let v = serde_json::to_value(&tl).unwrap();
    assert_eq!(v["rows"][0]["target"]["kind"], "named_camera");
    assert_eq!(v["rows"][0]["group"], "camera");
    assert_eq!(v["groups"][0][1], "Cameras");
    assert_eq!(v["rows"][4]["keys"][0]["summary"], "1");
}

#[test]
fn old_files_and_new_options_read_and_write_the_same() {
    // a track as it was written before the options: no `options` member, and it reads back
    let old = r#"{"name":"a","fps":10,"duration":2.0,"tracks":[{"target":{"kind":"parameter","name":"w"},"keys":[{"time":0.0,"value":1.0,"easing":"linear"}]}]}"#;
    let a: Animation = serde_json::from_str(old).unwrap();
    assert!(a.tracks[0].options.is_default() && a.cuts.is_empty());
    assert_eq!(serde_json::to_string(&a).unwrap(), old);
    let mut b = a.clone();
    b.set_track_options(&param("w"), Some(true), None).unwrap();
    let text = serde_json::to_string(&b).unwrap();
    assert!(text.contains(r#""options":{"smooth":true}"#), "{text}");
    let back: Animation = serde_json::from_str(&text).unwrap();
    assert_eq!(back, b);
}

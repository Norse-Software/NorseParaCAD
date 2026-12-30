#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Animated light (F15.1b): the sun, the lamps and the exposure as tracks. Every expected value
//! is worked out here from the formulas of the easings; a frame without light keys is checked
//! against a sha256 taken before the lights became tracks.

mod common;

use common::{Rig, w_track};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn sha(path: &std::path::Path) -> String {
    Sha256::digest(std::fs::read(path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn key(rig: &mut Rig, target: Value, time: f64, value: Value, easing: &str) {
    rig.ok(
        "anim.key_set",
        json!({"target": target, "time": time, "value": value, "easing": easing}),
    );
}

fn sun(az: f64, el: f64, i: f64) -> Value {
    json!({"azimuth_deg": az, "elevation_deg": el, "intensity": i})
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} against {b}");
}

fn evaluate(rig: &mut Rig, t: f64) -> Value {
    rig.ok("anim.evaluate", json!({"time": t}))
}

#[test]
fn the_middle_of_a_pair_of_sun_exposure_and_lamp_keys_is_the_formula() {
    let mut rig = Rig::new("light-mid");
    rig.cube(40.0);
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 10, "duration": 2}),
    );
    // ease_in: u^2 at the middle (0.25); ease_out: 1 - (1 - u)^2 (0.75); linear 0.5
    key(
        &mut rig,
        json!({"kind": "light_sun"}),
        0.0,
        sun(40.0, 10.0, 0.5),
        "ease_in",
    );
    key(
        &mut rig,
        json!({"kind": "light_sun"}),
        2.0,
        sun(240.0, 70.0, 2.5),
        "linear",
    );
    key(
        &mut rig,
        json!({"kind": "exposure"}),
        0.0,
        json!(-1.0),
        "ease_out",
    );
    key(
        &mut rig,
        json!({"kind": "exposure"}),
        2.0,
        json!(2.0),
        "linear",
    );
    let lamp = json!({"kind": "light_point", "index": 0});
    key(
        &mut rig,
        lamp.clone(),
        0.0,
        json!({"position": [0, 0, 100], "strength": 1}),
        "linear",
    );
    key(
        &mut rig,
        lamp,
        2.0,
        json!({"position": [100, -40, 20], "strength": 5}),
        "linear",
    );
    let r = evaluate(&mut rig, 1.0);
    let l = &r["lighting"];
    assert_eq!(l["preset"], json!("custom"));
    near(
        l["sun"]["azimuth_deg"].as_f64().unwrap(),
        40.0 + 200.0 * 0.25,
    );
    near(
        l["sun"]["elevation_deg"].as_f64().unwrap(),
        10.0 + 60.0 * 0.25,
    );
    near(l["sun"]["intensity"].as_f64().unwrap(), 0.5 + 2.0 * 0.25);
    near(l["exposure"].as_f64().unwrap(), -1.0 + 3.0 * 0.75);
    let lamp = &l["lights"][0];
    assert_eq!(lamp["kind"], json!("point"));
    near(lamp["position"][0].as_f64().unwrap(), 50.0);
    near(lamp["position"][1].as_f64().unwrap(), -20.0);
    near(lamp["position"][2].as_f64().unwrap(), 60.0);
    near(lamp["intensity"].as_f64().unwrap(), 3.0);
    // before the first key and after the last the value holds
    let end = evaluate(&mut rig, 2.0);
    near(end["lighting"]["exposure"].as_f64().unwrap(), 2.0);
    near(
        end["lighting"]["sun"]["azimuth_deg"].as_f64().unwrap(),
        240.0,
    );
    // `anim.apply` hands the same lighting back and changes nothing in the model
    let v0 = rig.volume();
    let ap = rig.ok("anim.apply", json!({"time": 1.0}));
    assert_eq!(ap["lighting"], *l);
    near(rig.volume(), v0);
}

#[test]
fn without_light_tracks_there_is_no_lighting_and_a_light_track_does_not_disturb_others() {
    let mut rig = Rig::new("light-none");
    rig.cube(40.0);
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 10, "duration": 2}),
    );
    key(&mut rig, w_track(), 0.0, json!(40), "linear");
    key(&mut rig, w_track(), 2.0, json!(80), "linear");
    assert!(evaluate(&mut rig, 1.0).get("lighting").is_none());
    key(
        &mut rig,
        json!({"kind": "exposure"}),
        0.0,
        json!(0),
        "linear",
    );
    key(
        &mut rig,
        json!({"kind": "exposure"}),
        2.0,
        json!(1),
        "linear",
    );
    let r = evaluate(&mut rig, 1.0);
    near(r["lighting"]["exposure"].as_f64().unwrap(), 0.5);
    // only the exposure is in the lighting: no sun, no lamps
    assert!(r["lighting"].get("sun").is_none());
    assert!(r["lighting"].get("lights").is_none());
    rig.ok("anim.apply", json!({"time": 1.0}));
    near(rig.param("w"), 60.0);
}

#[test]
fn values_out_of_range_and_wrong_shapes_are_refused_in_plain_words() {
    let mut rig = Rig::new("light-bad");
    rig.cube(40.0);
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 10, "duration": 2}),
    );
    let set = |rig: &mut Rig, target: Value, value: Value| {
        rig.err(
            "anim.key_set",
            json!({"target": target, "time": 0, "value": value}),
        )
    };
    let cases = [
        (json!({"kind": "exposure"}), json!(4.5), "between -4 and 4"),
        (
            json!({"kind": "exposure"}),
            json!("bright"),
            "must be a number",
        ),
        (
            json!({"kind": "light_sun"}),
            sun(361.0, 10.0, 1.0),
            "azimuth_deg",
        ),
        (
            json!({"kind": "light_sun"}),
            sun(10.0, 91.0, 1.0),
            "elevation_deg",
        ),
        (
            json!({"kind": "light_sun"}),
            sun(10.0, 10.0, 11.0),
            "intensity",
        ),
        (json!({"kind": "light_sun"}), json!(3), "sun key"),
        (
            json!({"kind": "light_sun"}),
            json!({"azimuth_deg": 3}),
            "sun key",
        ),
        (
            json!({"kind": "light_point", "index": 4}),
            json!({"position": [0, 0, 1], "strength": 1}),
            "from 0 to 3",
        ),
        (
            json!({"kind": "light_point", "index": 0}),
            json!({"position": [0, 0, 1], "strength": 101}),
            "strength",
        ),
        (
            json!({"kind": "light_point", "index": 0}),
            json!(1),
            "lamp key",
        ),
    ];
    for (t, v, word) in cases {
        let (code, msg) = set(&mut rig, t.clone(), v.clone());
        assert_eq!(code, "invalid_input", "{t} {v}: {msg}");
        assert!(msg.contains(word), "{t} {v}: {msg}");
    }
    // a lamp that would leave a gap (lamp 1 without lamp 0) is refused when the frames are lit
    key(
        &mut rig,
        json!({"kind": "light_point", "index": 1}),
        0.0,
        json!({"position": [0, 0, 50], "strength": 1}),
        "linear",
    );
    let (_, msg) = rig.err("anim.evaluate", json!({"time": 0}));
    assert!(msg.contains("Lamp 1"), "{msg}");
    // and nothing was stored by the refused keys
    let g = rig.ok("anim.get", json!({}));
    assert_eq!(g["tracks"].as_array().unwrap().len(), 1);
}

#[test]
fn a_saved_animation_with_light_keys_reads_back_the_same_and_undo_takes_a_key_away() {
    let mut rig = Rig::new("light-save");
    rig.cube(40.0);
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 10, "duration": 2}),
    );
    key(
        &mut rig,
        json!({"kind": "light_sun"}),
        0.5,
        sun(10.0, 20.0, 1.5),
        "ease_in_out",
    );
    let lamp = json!({"kind": "light_point", "index": 0});
    key(
        &mut rig,
        lamp,
        1.0,
        json!({"position": [1.5, 2.5, 0.1 + 0.2], "strength": 2}),
        "linear",
    );
    key(
        &mut rig,
        json!({"kind": "exposure"}),
        1.0,
        json!(-2.5),
        "step",
    );
    let before = rig.ok("anim.get", json!({}));
    rig.ok("document.save", json!({"path": "lights.sforge"}));
    let mut other = Rig::new("light-save2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "lights.sforge"}));
    assert_eq!(other.ok("anim.get", json!({})), before);
    assert_eq!(
        other.ok("anim.evaluate", json!({"time": 1.0})),
        rig.ok("anim.evaluate", json!({"time": 1.0}))
    );
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("anim.get", json!({}))["tracks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

// ------------------------------------------------------------------ pictures

const OPTIONS: fn() -> Value = || {
    json!({"width": 160, "height": 120, "samples": 1, "background": "sky",
           "ground": true, "shadows": true, "seed": 7, "reflections": false,
           "ambient_occlusion": false, "perspective": true,
           "view": {"eye": [100, -90, 70], "target": [0, 0, 10], "up": [0, 0, 1], "fov_deg": 40}})
};

fn box_part(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "w", "expression": 40}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": "w", "c": 20}),
    );
}

fn render(rig: &mut Rig, dir: &str, extra: Value) -> Value {
    let mut args = OPTIONS();
    args["directory"] = json!(dir);
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    rig.ok("anim.render", args)
}

fn direct(rig: &mut Rig, name: &str, lighting: Value) -> std::path::PathBuf {
    let mut args = OPTIONS();
    args["path"] = json!(name);
    args["lighting"] = lighting;
    rig.ok("view.render_realistic", args);
    rig.dir.join(name)
}

/// The sha256 of the first frame of an animation with a parameter track and no light keys,
/// taken with the code as it was before the lights became tracks.
const FRAME_BEFORE: &str = "bb64a32c0900a3552d5e9621b7e3fcef6bb0896a59547235ed57d2dfe67c1654";

#[test]
fn a_frame_without_light_keys_is_the_frame_of_before() {
    let mut rig = Rig::new("light-same");
    box_part(&mut rig);
    rig.ok("anim.create", json!({"name": "a", "fps": 1, "duration": 1}));
    key(&mut rig, w_track(), 0.0, json!(40), "linear");
    key(&mut rig, w_track(), 1.0, json!(60), "linear");
    render(&mut rig, "plain", json!({}));
    assert_eq!(sha(&rig.dir.join("plain/frame_0001.png")), FRAME_BEFORE);
    // the lighting of the caller passes on untouched when no track is a light
    render(
        &mut rig,
        "studio",
        json!({"lighting": {"preset": "studio"}}),
    );
    let d = direct(&mut rig, "studio_direct.png", json!({"preset": "studio"}));
    assert_eq!(sha(&rig.dir.join("studio/frame_0001.png")), sha(&d));
}

#[test]
fn a_frame_in_the_middle_of_light_keys_is_the_picture_the_formula_lighting_gives() {
    let mut rig = Rig::new("light-frames");
    box_part(&mut rig);
    rig.ok("anim.create", json!({"name": "a", "fps": 2, "duration": 1}));
    key(
        &mut rig,
        json!({"kind": "light_sun"}),
        0.0,
        sun(0.0, 20.0, 1.0),
        "linear",
    );
    key(
        &mut rig,
        json!({"kind": "light_sun"}),
        1.0,
        sun(180.0, 60.0, 3.0),
        "linear",
    );
    key(
        &mut rig,
        json!({"kind": "exposure"}),
        0.0,
        json!(0),
        "linear",
    );
    key(
        &mut rig,
        json!({"kind": "exposure"}),
        1.0,
        json!(1),
        "linear",
    );
    let lamp = json!({"kind": "light_point", "index": 0});
    key(
        &mut rig,
        lamp.clone(),
        0.0,
        json!({"position": [60, 0, 80], "strength": 0}),
        "linear",
    );
    key(
        &mut rig,
        lamp,
        1.0,
        json!({"position": [-20, 40, 80], "strength": 4}),
        "linear",
    );
    let r = render(&mut rig, "lit", json!({}));
    assert_eq!(r["files"].as_array().unwrap().len(), 3);
    // frame 2 is at 0.5 s: half way
    let half = json!({"preset": "custom",
        "sun": {"azimuth_deg": 90.0, "elevation_deg": 40.0, "intensity": 2.0},
        "exposure": 0.5,
        "lights": [{"kind": "point", "position": [20.0, 20.0, 80.0], "intensity": 2.0}]});
    let d = direct(&mut rig, "half.png", half);
    assert_eq!(
        sha(&rig.dir.join("lit/frame_0002.png")),
        sha(&d),
        "the middle frame is the picture of the formula lighting"
    );
    // the three frames differ from each other
    let (a, b, c) = (1..=3)
        .map(|n| sha(&rig.dir.join(format!("lit/frame_{n:04}.png"))))
        .collect::<Vec<_>>()
        .into_iter()
        .fold((String::new(), String::new(), String::new()), |acc, h| {
            if acc.0.is_empty() {
                (h, acc.1, acc.2)
            } else if acc.1.is_empty() {
                (acc.0, h, acc.2)
            } else {
                (acc.0, acc.1, h)
            }
        });
    assert!(a != b && b != c && a != c);
    // the lighting of the caller is the base: its preset stays and a track overrides its sun
    let mut args = OPTIONS();
    args["directory"] = json!("base");
    args["lighting"] = json!({"preset": "studio", "sky_intensity": 0.5});
    rig.ok("anim.render", args);
    let half = json!({"preset": "studio", "sky_intensity": 0.5,
        "sun": {"azimuth_deg": 90.0, "elevation_deg": 40.0, "intensity": 2.0},
        "exposure": 0.5,
        "lights": [{"kind": "point", "position": [20.0, 20.0, 80.0], "intensity": 2.0}]});
    let d = direct(&mut rig, "half_studio.png", half);
    assert_eq!(sha(&rig.dir.join("base/frame_0002.png")), sha(&d));
}

#[test]
fn the_model_mixes_suns_and_lamps_by_the_easing_and_reads_them_back_from_json() {
    use sf_anim::model::{Easing, Key, KeyValue, PointValue, SunValue, Track};
    let sun_key = |t: f64, az: f64, e: Easing| Key {
        time: t,
        value: KeyValue::Sun(SunValue {
            azimuth_deg: az,
            elevation_deg: az / 2.0,
            intensity: 1.0 + az / 100.0,
        }),
        easing: e,
    };
    let track = Track {
        options: Default::default(),
        target: sf_anim::model::Target::LightSun,
        keys: vec![
            sun_key(1.0, 20.0, Easing::EaseInOut),
            sun_key(3.0, 100.0, Easing::Linear),
        ],
    };
    // a quarter of the way: u = 0.25, ease_in_out gives 2u^2 = 0.125
    let Some(KeyValue::Sun(s)) = track.sample(1.5) else {
        panic!("not a sun");
    };
    near(s.azimuth_deg, 20.0 + 80.0 * 0.125);
    near(s.elevation_deg, 10.0 + 40.0 * 0.125);
    near(s.intensity, 1.2 + 0.8 * 0.125);
    // before and after the keys the value holds
    assert_eq!(track.sample(0.0), Some(track.keys[0].value));
    assert_eq!(track.sample(9.0), Some(track.keys[1].value));
    let lamp = |t: f64, x: f64| Key {
        time: t,
        value: KeyValue::Point(PointValue {
            position: [x, -x, 2.0 * x],
            strength: x / 10.0,
        }),
        easing: Easing::Step,
    };
    let track = Track {
        options: Default::default(),
        target: sf_anim::model::Target::LightPoint { index: 3 },
        keys: vec![lamp(0.0, 10.0), lamp(2.0, 30.0)],
    };
    // a step holds the first key until the second is reached
    assert_eq!(track.sample(1.999), Some(track.keys[0].value));
    assert_eq!(track.sample(2.0), Some(track.keys[1].value));
    // the JSON of a sun and a lamp reads back as the same kind
    for k in track
        .keys
        .iter()
        .chain([sun_key(0.0, 12.5, Easing::EaseOut)].iter())
    {
        let text = serde_json::to_string(k).unwrap();
        let back: Key = serde_json::from_str(&text).unwrap();
        assert_eq!(&back, k, "{text}");
    }
    assert!(
        serde_json::from_str::<Key>(r#"{"time":0,"value":{"azimuth_deg":1,"bogus":2}}"#).is_err()
    );
}

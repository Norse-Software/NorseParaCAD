#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The light of a realistic picture (F15.1a): presets, the sun, the sky, exposure and point
//! lights, checked against geometry and formulas worked out in the tests.

use std::path::PathBuf;
use std::rc::Rc;

use base64::Engine;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sha2::{Digest, Sha256};

fn setup(dir: &std::path::Path) -> (Rc<CommandRegistry>, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let r = Rc::new(r);
    let mut s = Session::new();
    s.project_dir = Some(dir.to_path_buf());
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn project(label: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-light-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn block(r: &CommandRegistry, s: &mut Session) {
    run(r, s, "part.new", json!({}));
    let v = run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
}

fn png_of(result: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(result["image"]["data_base64"].as_str().unwrap())
        .unwrap()
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The pictures of today's code (before F15.1a), made with seed 1: a perspective view with
/// reflections and occlusion, a parallel view from above, and a white background.
#[test]
fn the_default_picture_is_the_picture_of_before_the_lights_came() {
    let dir = project("same");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cases = [
        json!({"width": 128, "height": 96, "samples": 2, "seed": 1}),
        json!({"width": 64, "height": 48, "samples": 1, "seed": 1,
               "view": {"eye": [20, 20, 100], "target": [20, 20, 20], "up": [0, 1, 0], "ortho_height": 48}}),
        json!({"width": 96, "height": 72, "samples": 3, "seed": 1, "background": "white",
               "view": "front", "ground": false}),
    ];
    // sha256 of each PNG, taken with the code as it was before any change for the lights
    let before = [
        "1d17ccc2fbd970a5c28aa3a103df3e5ab701a45c7b2f78d5c1ff1c9b52c3c8a1",
        "ab616b9264b47a8583a59b6e0b91ac9e6389ca78fd29a85222a0531655bb3200",
        "af22755e09a61f5404a3dcfff511afcf7a052a9b4d0df2a32c1d364633d954b2",
    ];
    for (c, want) in cases.iter().zip(before) {
        let v = run(&r, &mut s, "view.render_realistic", c.clone());
        assert_eq!(v["ok"], json!(true), "{v}");
        assert_eq!(sha(&png_of(&v["result"])), want, "{c}");
        // saying `daylight` is the same as saying nothing
        let mut d = c.clone();
        d["lighting"] = json!({"preset": "daylight"});
        let v = run(&r, &mut s, "view.render_realistic", d);
        assert_eq!(sha(&png_of(&v["result"])), want, "daylight: {c}");
    }
}

// ------------------------------------------------------------------ pictures and geometry

struct Picture {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Picture {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.w + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    /// The mean of each colour channel over a rectangle of pixels (x0..x1, y0..y1).
    fn mean(&self, x0: u32, x1: u32, y0: u32, y1: u32) -> [f64; 3] {
        let mut s = [0.0; 3];
        for y in y0..y1 {
            for x in x0..x1 {
                for (k, v) in s.iter_mut().enumerate() {
                    *v += f64::from(self.at(x, y)[k]);
                }
            }
        }
        let n = f64::from((x1 - x0) * (y1 - y0));
        s.map(|v| v / n)
    }

    fn grey(&self, x: u32, y: u32) -> f64 {
        let p = self.at(x, y);
        (f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2])) / 3.0
    }
}

fn decode(bytes: &[u8]) -> Picture {
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    Picture {
        w: info.width,
        h: info.height,
        rgba: buf,
    }
}

/// Ask for a picture; the answer and the picture.
fn shoot(r: &CommandRegistry, s: &mut Session, args: Value) -> (Value, Picture) {
    let v = run(r, s, "view.render_realistic", args);
    assert_eq!(v["ok"], json!(true), "{v}");
    let res = v["result"].clone();
    let p = decode(&png_of(&res));
    (res, p)
}

type V3 = [f64; 3];

fn unit(v: V3) -> V3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / n)
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// A parallel camera as the command takes it, with the pixel a world point lands in worked out
/// from the camera's right and up vectors (a continuous position: the centre of pixel i is
/// i + 0.5).
struct Ortho {
    eye: V3,
    target: V3,
    up: V3,
    height: f64,
    w: u32,
    h: u32,
}

impl Ortho {
    fn json(&self) -> Value {
        json!({"eye": self.eye, "target": self.target, "up": self.up, "ortho_height": self.height})
    }

    fn project(&self, p: V3) -> (f64, f64) {
        let f = unit([0, 1, 2].map(|k| self.target[k] - self.eye[k]));
        let r = unit(cross(f, self.up));
        let u = cross(r, f);
        let rel = [0, 1, 2].map(|k| p[k] - self.target[k]);
        let aspect = f64::from(self.w) / f64::from(self.h);
        (
            (dot(rel, r) / (self.height * aspect) + 0.5) * f64::from(self.w),
            (0.5 - dot(rel, u) / self.height) * f64::from(self.h),
        )
    }
}

/// Looking straight down: X to the right, Y up, 1 mm a pixel in a 160 x 120 picture whose
/// middle is (20, 20).
fn down() -> Ortho {
    Ortho {
        eye: [20.0, 20.0, 300.0],
        target: [20.0, 20.0, 0.0],
        up: [0.0, 1.0, 0.0],
        height: 120.0,
        w: 160,
        h: 120,
    }
}

/// A small foot (2 x 2 x 1 mm at the origin) that sets the floor at z = 0, and a plate
/// (10 x 10 x 2 mm) floating over (50..60, 50..60) at heights 40 to 42.
fn floating(r: &CommandRegistry, s: &mut Session) {
    run(r, s, "part.new", json!({}));
    for p in [
        json!({"kind": "box", "a": 2, "b": 2, "c": 1}),
        json!({"kind": "box", "a": 10, "b": 10, "c": 2, "operation": "new", "origin": [50, 50, 40]}),
    ] {
        let v = run(r, s, "feature.add_primitive", p);
        assert_eq!(v["ok"], json!(true), "{v}");
    }
}

/// Seen from the south and 45 degrees up, so the floor under the plate is in view.
fn slanted() -> Ortho {
    slanted_at(50.0)
}

/// The same, looking at the floor at x = `x`.
fn slanted_at(x: f64) -> Ortho {
    let d = std::f64::consts::FRAC_1_SQRT_2;
    let target = [x, 40.0, 0.0];
    Ortho {
        eye: [target[0], target[1] - 300.0 * d, 300.0 * d],
        target,
        up: [0.0, 0.0, 1.0],
        height: 120.0,
        w: 160,
        h: 120,
    }
}

fn plain(cam: &Ortho, lighting: Value) -> Value {
    json!({
        "width": cam.w, "height": cam.h, "samples": 1, "seed": 1,
        "view": cam.json(), "ambient_occlusion": false, "reflections": false,
        "lighting": lighting,
    })
}

/// The pixels where the key light's shadow lies: those that change when shadows are switched
/// off, between the rows `rows.0` and `rows.1` (to keep the foot's small shadow out).
fn shadow_centre(
    r: &CommandRegistry,
    s: &mut Session,
    cam: &Ortho,
    lighting: Value,
    rows: (f64, f64),
) -> (f64, f64, usize) {
    let on = plain(cam, lighting);
    let mut off = on.clone();
    off["shadows"] = json!(false);
    let (_, a) = shoot(r, s, on);
    let (_, b) = shoot(r, s, off);
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0usize);
    for y in 0..a.h {
        for x in 0..a.w {
            let (p, q) = (a.at(x, y), b.at(x, y));
            let diff: i32 = (0..3)
                .map(|k| (i32::from(p[k]) - i32::from(q[k])).abs())
                .sum();
            if diff > 60 && f64::from(y) + 0.5 > rows.0 && f64::from(y) + 0.5 < rows.1 {
                sx += f64::from(x) + 0.5;
                sy += f64::from(y) + 0.5;
                n += 1;
            }
        }
    }
    assert!(n > 20, "found only {n} pixels of shadow");
    (sx / n as f64, sy / n as f64, n)
}

// ------------------------------------------------------------------ the sun

#[test]
fn a_sun_straight_above_puts_the_shadow_under_the_plate() {
    let dir = project("sun90");
    let (r, mut s) = setup(&dir);
    floating(&r, &mut s);
    let cam = slanted();
    let lighting =
        json!({"preset": "custom", "sun": {"azimuth_deg": 0, "elevation_deg": 90, "softness": 0}});
    // the shadow is the plate's footprint, centred on (55, 55) on the floor z = 0; rows above
    // y = 30 keep the foot's own shadow out
    let (px, py) = cam.project([55.0, 55.0, 0.0]);
    let (cx, cy, n) = shadow_centre(
        &r,
        &mut s,
        &cam,
        lighting,
        (0.0, cam.project([55.0, 30.0, 0.0]).1),
    );
    assert!(
        (cx - px).abs() <= 1.0 && (cy - py).abs() <= 1.0,
        "shadow at ({cx}, {cy}), expected ({px}, {py})"
    );
    // its size: 10 x 10 mm seen from 45 degrees is 10 pixels wide and 10 sin 45 high
    let want = 10.0 * 10.0 * std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        (n as f64 - want).abs() <= 0.15 * want,
        "{n} pixels, expected about {want}"
    );
}

#[test]
fn a_low_sun_throws_the_shadow_by_height_over_tan_of_the_elevation() {
    let dir = project("sun30");
    let (r, mut s) = setup(&dir);
    floating(&r, &mut s);
    let cam = slanted();
    // azimuth 90 is a sun in the east, so the shadow falls to the west (-X): the plate's top
    // (z = 42) is thrown 42 / tan 30 and its underside (z = 40) 40 / tan 30; the shadow of the
    // solid fills between, so its middle is thrown by 41 / tan 30
    let lighting =
        json!({"preset": "custom", "sun": {"azimuth_deg": 90, "elevation_deg": 30, "softness": 0}});
    let shift = 41.0 / 30f64.to_radians().tan();
    let (px, py) = cam.project([55.0 - shift, 55.0, 0.0]);
    let (cx, cy, _) = shadow_centre(
        &r,
        &mut s,
        &cam,
        lighting,
        (0.0, cam.project([55.0, 30.0, 0.0]).1),
    );
    assert!(
        (cx - px).abs() <= 1.0 && (cy - py).abs() <= 1.0,
        "shadow at ({cx}, {cy}), expected ({px}, {py})"
    );
    // and the other way for azimuth 270
    let lighting = json!({"preset": "custom", "sun": {"azimuth_deg": 270, "elevation_deg": 30, "softness": 0}});
    let cam = slanted_at(90.0);
    let (px, _) = cam.project([55.0 + shift, 55.0, 0.0]);
    let (cx, _, _) = shadow_centre(
        &r,
        &mut s,
        &cam,
        lighting,
        (0.0, cam.project([55.0, 30.0, 0.0]).1),
    );
    assert!((cx - px).abs() <= 1.0, "shadow at x {cx}, expected {px}");
    // a sun to the north (azimuth 0) throws it south (-Y): the middle moves down the floor
    let lighting =
        json!({"preset": "custom", "sun": {"azimuth_deg": 0, "elevation_deg": 30, "softness": 0}});
    let (px, py) = cam.project([55.0, 55.0 - shift, 0.0]);
    let (cx, cy, _) = shadow_centre(
        &r,
        &mut s,
        &cam,
        lighting,
        (cam.project([55.0, -5.0, 0.0]).1, 120.0),
    );
    assert!(
        (cx - px).abs() <= 1.0 && (cy - py).abs() <= 1.0,
        "shadow at ({cx}, {cy}), expected ({px}, {py})"
    );
}

#[test]
fn the_answer_says_the_lighting_that_was_used() {
    let dir = project("report");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let args = json!({"width": 32, "height": 24, "samples": 1,
        "lighting": {"preset": "studio", "exposure": 1.5, "sky_intensity": 2.0,
            "sun": {"azimuth_deg": 90, "elevation_deg": 30, "intensity": 2.0,
                    "colour": [255, 128, 0], "softness": 0.5},
            "lights": [{"kind": "spot", "position": [0, -100, 100], "target": [20, 20, 10],
                        "intensity": 3, "colour": [0, 255, 0], "radius": 4, "cone_deg": 30}]}});
    let (res, _) = shoot(&r, &mut s, args);
    let l = &res["lighting"];
    assert_eq!(l["preset"], "studio");
    assert!(
        (l["sun"]["azimuth_deg"].as_f64().unwrap() - 90.0).abs() < 1e-9,
        "{l}"
    );
    assert!(
        (l["sun"]["elevation_deg"].as_f64().unwrap() - 30.0).abs() < 1e-9,
        "{l}"
    );
    assert_eq!(l["sun"]["intensity"], 2.0);
    assert_eq!(l["sun"]["colour"], json!([255.0, 128.0, 0.0]));
    assert!(
        (l["sun"]["softness"].as_f64().unwrap() - 0.5).abs() < 1e-9,
        "{l}"
    );
    assert_eq!(l["sky_intensity"], 2.0);
    assert_eq!(l["exposure"], 1.5);
    assert_eq!(l["lights"].as_array().unwrap().len(), 1);
    let lamp = &l["lights"][0];
    assert_eq!(lamp["kind"], "spot");
    assert_eq!(lamp["target"], json!([20.0, 20.0, 10.0]));
    assert_eq!(lamp["cone_deg"], 30.0);
    assert_eq!(lamp["radius"], 4.0);
    // the reference distance is the diagonal of the 40 x 40 x 20 box
    let d = l["reference_distance_mm"].as_f64().unwrap();
    assert!(
        (d - (40.0f64 * 40.0 + 40.0 * 40.0 + 20.0 * 20.0).sqrt()).abs() < 1e-6,
        "{l}"
    );
    // nothing asked for: daylight, no extra lamps, exposure 0
    let (res, _) = shoot(&r, &mut s, json!({"width": 32, "height": 24, "samples": 1}));
    let l = &res["lighting"];
    assert_eq!(
        (
            l["preset"].as_str(),
            l["exposure"].as_f64(),
            l["sky_intensity"].as_f64()
        ),
        (Some("daylight"), Some(0.0), Some(1.0))
    );
    assert_eq!(l["lights"], json!([]));
    // the night preset has its own warm lamp, and says so
    let (res, _) = shoot(
        &r,
        &mut s,
        json!({"width": 32, "height": 24, "samples": 1, "lighting": {"preset": "night"}}),
    );
    assert_eq!(res["lighting"]["lights"][0]["preset"], true);
}

#[test]
fn a_sun_of_strength_nought_leaves_no_direct_light() {
    let dir = project("sun0");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = down();
    let sun = |i: f64| json!({"preset": "custom", "sun": {"elevation_deg": 90, "intensity": i, "colour": [255, 255, 255]}});
    let (_, lit) = shoot(&r, &mut s, plain(&cam, sun(1.0)));
    let (_, dark) = shoot(&r, &mut s, plain(&cam, sun(0.0)));
    // the top face of the box: x, y from 0 to 40 mm (inside, one pixel in from each edge)
    let (x0, y0) = cam.project([1.0, 39.0, 20.0]);
    let (x1, y1) = cam.project([39.0, 1.0, 20.0]);
    let (x0, x1, y0, y1) = (
        x0.ceil() as u32,
        x1.floor() as u32,
        y0.ceil() as u32,
        y1.floor() as u32,
    );
    let (a, b) = (lit.mean(x0, x1, y0, y1), dark.mean(x0, x1, y0, y1));
    // the body is drawn in the window's first colour; without the sun only the ambient light
    // 0.26, 0.27, 0.29 reaches its top face (no occlusion asked for): C * ambient
    let c = [214.0, 164.0, 40.0];
    let amb = [0.26, 0.27, 0.29];
    for k in 0..3 {
        let want = c[k] * amb[k];
        assert!(
            (b[k] - want).abs() <= 1.0,
            "channel {k}: {} without the sun, expected {want}",
            b[k]
        );
        // with a white sun of strength 1 straight above, the face gets C * (1 * cos 0) more
        // (and the fill light only adds), cut at 255
        let at_least = (255.0f64 - want).min(c[k]) - 1.0;
        assert!(
            a[k] - b[k] >= at_least,
            "channel {k}: {} with, {} without; the drop must be at least {at_least}",
            a[k],
            b[k]
        );
    }
    // and the whole picture is darker by at least that share of its pixels
    let drop_all = (0..lit.rgba.len())
        .step_by(4)
        .map(|i| {
            (0..3)
                .map(|k| f64::from(lit.rgba[i + k]) - f64::from(dark.rgba[i + k]))
                .sum::<f64>()
                / 3.0
        })
        .sum::<f64>()
        / f64::from(lit.w * lit.h);
    let share = f64::from((x1 - x0) * (y1 - y0)) / f64::from(lit.w * lit.h);
    let mean_drop: f64 = (0..3)
        .map(|k| (255.0f64 - c[k] * amb[k]).min(c[k]) - 1.0)
        .sum::<f64>()
        / 3.0;
    assert!(
        drop_all >= share * mean_drop,
        "the picture is {drop_all} darker, expected at least {}",
        share * mean_drop
    );
}

#[test]
fn the_colour_of_the_sun_tints_what_it_lights() {
    let dir = project("suncolour");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = down();
    let sun = |c: [u8; 3]| json!({"preset": "custom", "sun": {"elevation_deg": 90, "colour": c}});
    let (_, red) = shoot(&r, &mut s, plain(&cam, sun([255, 0, 0])));
    let (_, black) = shoot(&r, &mut s, plain(&cam, sun([0, 0, 0])));
    let (x, y) = (
        cam.project([20.0, 20.0, 20.0]).0 as u32,
        cam.project([20.0, 20.0, 20.0]).1 as u32,
    );
    let (a, b) = (red.at(x, y), black.at(x, y));
    // a black sun adds nothing in any channel; a red one adds only to red
    assert_eq!(a[1], b[1], "green must not change");
    assert_eq!(a[2], b[2], "blue must not change");
    assert!(a[0] > b[0] + 50, "red {} -> {}", b[0], a[0]);
}

/// The sharpest step between neighbouring pixels along the row of the floor at `y` mm (mean
/// of the three channels): a hard shadow edge is a step, a soft one a slope.
fn sharpest_step(p: &Picture, cam: &Ortho, y: f64) -> f64 {
    let row = cam.project([0.0, y, 0.0]).1 as u32;
    (0..p.w - 1)
        .map(|x| (p.grey(x + 1, row) - p.grey(x, row)).abs())
        .fold(0.0, f64::max)
}

#[test]
fn a_softer_sun_gives_a_softer_edge_to_the_shadow() {
    let dir = project("soft");
    let (r, mut s) = setup(&dir);
    floating(&r, &mut s);
    let cam = slanted();
    // along the row through the middle of the shadow of a sun in the east at 30 degrees: a
    // point sun gives an edge that is a step of the key light's whole share between two
    // pixels (0.78 * sin 30 * 226 = 88 bytes of grey), a sun of radius 20 degrees spreads it
    // over about 60 mm, so no pixel step is more than a few bytes
    let mut step = |soft: f64| {
        let lighting = json!({"preset": "custom", "sun": {"azimuth_deg": 90, "elevation_deg": 30, "softness": soft}});
        let mut a = plain(&cam, lighting);
        a["samples"] = json!(4);
        sharpest_step(&shoot(&r, &mut s, a).1, &cam, 55.0)
    };
    let hard = step(0.0);
    let soft = step(1.0);
    let medium = step(0.3);
    assert!(hard > 60.0, "a point sun's edge is a step of {hard}");
    assert!(
        soft < 0.25 * hard,
        "a soft sun's sharpest step is {soft}, a hard one's {hard}"
    );
    assert!(medium < hard && medium > soft, "{hard} {medium} {soft}");
}

// ------------------------------------------------------------------ the sky and exposure

/// A level view from the south, 1 mm a pixel: every ray runs along +Y, so the corner shows
/// the sky at the horizon.
fn level() -> Ortho {
    Ortho {
        eye: [20.0, -300.0, 20.0],
        target: [20.0, 20.0, 20.0],
        up: [0.0, 0.0, 1.0],
        height: 120.0,
        w: 160,
        h: 120,
    }
}

#[test]
fn exposure_multiplies_the_light_by_two_to_the_stops() {
    let dir = project("exposure");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = level();
    // colours are display values (a byte over 255, no gamma step), so a pixel that sees only
    // the sky is horizon colour * sky_intensity * 2^exposure, cut at 1. The horizon is
    // 0.92, 0.93, 0.95; with the sky at 0.4 it is 94, 95, 97 as bytes
    let horizon: [f64; 3] = [0.92, 0.93, 0.95];
    let mut sky = |e: f64| {
        let (_, p) = shoot(
            &r,
            &mut s,
            plain(&cam, json!({"sky_intensity": 0.4, "exposure": e})),
        );
        p.at(2, 2)
    };
    let base = sky(0.0);
    for k in 0..3 {
        let want = (horizon[k] * 0.4 * 255.0).round();
        assert!(
            (f64::from(base[k]) - want).abs() <= 1.0,
            "channel {k}: {} expected {want}",
            base[k]
        );
    }
    for (stops, factor) in [(1.0, 2.0), (-1.0, 0.5), (0.5, 2f64.sqrt())] {
        let p = sky(stops);
        for k in 0..3 {
            let want = horizon[k] * 0.4 * 255.0 * factor;
            // each side of the comparison is a rounded byte: 0.5 of a byte, plus 2 % of the value
            assert!(
                (f64::from(p[k]) - want).abs() <= 0.02 * want + 0.5,
                "{stops} stops, channel {k}: {} expected {want}",
                p[k]
            );
        }
    }
    // exposure +1 doubles the byte of the unlit sky pixel within 2 % of the doubled byte
    let up = sky(1.0);
    for k in 0..3 {
        let double = 2.0 * f64::from(base[k]);
        assert!(
            (f64::from(up[k]) - double).abs() <= 0.02 * double,
            "channel {k}: {} against {double}",
            up[k]
        );
    }
    // two stops on a bright sky are cut at white, not wrapped round
    let (_, bright) = shoot(&r, &mut s, plain(&cam, json!({"exposure": 2.0})));
    assert_eq!(&bright.at(2, 2)[..3], &[255, 255, 255]);
    // the transparency is not touched by exposure
    assert_eq!(bright.at(2, 2)[3], 255);
}

#[test]
fn the_sky_strength_scales_the_sky_and_the_light_it_gives() {
    let dir = project("sky");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = level();
    let mut px = |l: Value| shoot(&r, &mut s, plain(&cam, l)).1.at(2, 2);
    // half the sky at one more stop is the whole sky: 0.92 * 255 = 235 (within a byte each)
    let a = px(json!({"sky_intensity": 0.5, "exposure": 1.0}));
    let b = px(json!({}));
    for k in 0..3 {
        assert!(
            (i32::from(a[k]) - i32::from(b[k])).abs() <= 1,
            "{a:?} {b:?}"
        );
    }
    // no sky at all is black
    assert_eq!(&px(json!({"sky_intensity": 0}))[..3], &[0, 0, 0]);
    // looking straight up, the rays see the top of the sky (0.52, 0.66, 0.86), scaled too
    let up = Ortho {
        eye: [20.0, 20.0, -300.0],
        target: [20.0, 20.0, 20.0],
        up: [0.0, 1.0, 0.0],
        height: 120.0,
        w: 160,
        h: 120,
    };
    let mut top = |l: Value| shoot(&r, &mut s, plain(&up, l)).1.at(2, 2);
    let (one, half) = (top(json!({})), top(json!({"sky_intensity": 0.5})));
    for (k, v) in [0.52, 0.66, 0.86].into_iter().enumerate() {
        assert!((f64::from(one[k]) - v * 255.0).abs() <= 1.0, "{one:?}");
        assert!((f64::from(half[k]) - v * 127.5).abs() <= 1.0, "{half:?}");
    }

    // the ambient light is scaled too: with the sun off, a face lit only by the sky is twice as
    // bright with twice the sky (C * 0.26 * 2)
    let down = down();
    let mut face = |sky: f64| {
        let (_, p) = shoot(
            &r,
            &mut s,
            plain(
                &down,
                json!({"sky_intensity": sky, "sun": {"intensity": 0}}),
            ),
        );
        let (x, y) = down.project([20.0, 20.0, 20.0]);
        p.at(x as u32, y as u32)
    };
    let (one, two) = (face(1.0), face(2.0));
    assert!((f64::from(one[0]) - 214.0 * 0.26).abs() <= 1.0, "{one:?}");
    assert!(
        (f64::from(two[0]) - 2.0 * 214.0 * 0.26).abs() <= 1.0,
        "{two:?}"
    );
}

// ------------------------------------------------------------------ lamps

/// Light from lamps only: no sun, no sky.
fn lamps_only(lamps: Value) -> Value {
    json!({"preset": "custom", "sun": {"intensity": 0}, "sky_intensity": 0, "lights": lamps})
}

fn floor_byte(p: &Picture, cam: &Ortho, x: f64, y: f64) -> [f64; 3] {
    let (px, py) = cam.project([x, y, 0.0]);
    let a = p.at(px as u32, py as u32);
    [0, 1, 2].map(|k| f64::from(a[k]))
}

#[test]
fn a_lamp_lights_the_floor_by_the_inverse_square_and_the_cosine() {
    let dir = project("lamp");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = down();
    // the floor (z = 0) is the colour 226, 226, 230 and lit by lamps only: byte = G * E * 255
    // with E = I * (D / d)^2 * cos, D the diagonal of the box (60 mm), d the distance from the
    // lamp and cos the angle between the floor's normal and the way to the lamp. The lamp
    // stands at pixel centres, so the pixel under it is exactly under.
    let big_d = 60.0f64;
    let g = [226.0, 226.0, 230.0];
    let expect = |i: f64, h: f64, a: f64| {
        let d2 = h * h + a * a;
        g.map(|c| c * i * big_d * big_d / d2 * (h / d2.sqrt()))
    };
    let lamp = |z: f64| json!([{"kind": "point", "position": [-39.5, 20.5, z], "intensity": 0.2, "radius": 0}]);
    let mut shot = |z: f64| shoot(&r, &mut s, plain(&cam, lamps_only(lamp(z)))).1;
    let near = shot(30.0);
    let under = floor_byte(&near, &cam, -39.5, 20.5);
    let slant = floor_byte(&near, &cam, -39.5, 50.5);
    let want_under = expect(0.2, 30.0, 0.0);
    let want_slant = expect(0.2, 30.0, 30.0);
    for k in 0..3 {
        assert!(
            (under[k] - want_under[k]).abs() <= 1.0,
            "under: {under:?} expected {want_under:?}"
        );
        assert!(
            (slant[k] - want_slant[k]).abs() <= 1.0,
            "slant: {slant:?} expected {want_slant:?}"
        );
    }
    // the ratio of the two is (30 / 42.43)^3 = 0.354 (distance squared, then the cosine); each
    // byte is rounded by up to 0.5, so the ratio is good to 0.5/under + 0.5/slant
    let ratio = slant[0] / under[0];
    let tolerance = 0.5 / under[0] + 0.5 / slant[0];
    let want_ratio = (30.0f64 / (30.0f64 * 30.0 + 30.0 * 30.0).sqrt()).powi(3);
    assert!(
        (ratio - want_ratio).abs() <= tolerance + 0.005,
        "ratio {ratio}, expected {want_ratio}"
    );
    // twice as high, the same point is a quarter as bright
    let far = shot(60.0);
    let under_far = floor_byte(&far, &cam, -39.5, 20.5);
    let q = under_far[0] / under[0];
    assert!(
        (q - 0.25).abs() <= 0.5 / under[0] + 0.5 / under_far[0] + 0.005,
        "quarter: {q}"
    );
    // a lamp of half the strength is half as bright (to a byte)
    let mut half = lamp(30.0);
    half[0]["intensity"] = json!(0.1);
    let (_, p) = shoot(&r, &mut s, plain(&cam, lamps_only(half)));
    let h = floor_byte(&p, &cam, -39.5, 20.5);
    assert!(
        (h[0] - under[0] / 2.0).abs() <= 1.0,
        "{h:?} against {under:?}"
    );
    // a red lamp lights only the red channel
    let mut red = lamp(30.0);
    red[0]["colour"] = json!([255, 0, 0]);
    let (_, p) = shoot(&r, &mut s, plain(&cam, lamps_only(red)));
    let c = floor_byte(&p, &cam, -39.5, 20.5);
    assert!(
        (c[0] - under[0]).abs() <= 1.0 && c[1] == 0.0 && c[2] == 0.0,
        "{c:?}"
    );
    // a lamp below the floor lights nothing on it
    let (_, p) = shoot(&r, &mut s, plain(&cam, lamps_only(lamp(-30.0))));
    assert_eq!(floor_byte(&p, &cam, -39.5, 20.5), [0.0; 3]);
}

#[test]
fn a_lamp_is_shut_out_by_the_box() {
    let dir = project("lampshadow");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = down();
    // a lamp at (-5.5, 20.5), 30 mm up, beside the box (x from 0 to 40, up to z = 20): the floor
    // at x = 45.5 is on the other side, and the line from it to the lamp is at height
    // 30 * 5.5 / 51 = 3.2 mm where it crosses the box's side at x = 40, so the box is in the way
    let lamp =
        json!([{"kind": "point", "position": [-5.5, 20.5, 30.0], "intensity": 0.5, "radius": 0}]);
    let (_, p) = shoot(&r, &mut s, plain(&cam, lamps_only(lamp)));
    // the floor at x = -20.5 is lit (nothing in the way); the box's top at (20.5, 20.5) is lit
    // from the side (it faces up, the lamp is above its level at z = 30 > 20)
    let lit = floor_byte(&p, &cam, -20.5, 20.5);
    assert!(lit[0] > 40.0, "{lit:?}");
    let top = p.at(
        cam.project([20.5, 20.5, 20.0]).0 as u32,
        cam.project([20.5, 20.5, 20.0]).1 as u32,
    );
    assert!(top[0] > 20, "{top:?}");
    // the floor beyond the box, at (45.5, 20.5), has the box between it and the lamp at the
    // height the line crosses x = 0..40: it is dark
    let hidden = floor_byte(&p, &cam, 45.5, 20.5);
    assert_eq!(
        hidden, [0.0; 3],
        "the floor behind the box must get no light"
    );
}

#[test]
fn a_spot_lights_only_inside_its_cone() {
    let dir = project("spot");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = down();
    // a spot 60 mm up shining straight down with a 40 degree cone (half angle 20): the floor
    // at 10 mm from the axis is 9.5 degrees off it, inside the full part (16 degrees), so it
    // gets the light of a point lamp; at 30 mm it is 26.6 degrees off, outside, and dark
    let spot = json!([{"kind": "spot", "position": [-39.5, 20.5, 60.0], "target": [-39.5, 20.5, 0.0],
                       "intensity": 0.5, "cone_deg": 40, "radius": 0}]);
    let point =
        json!([{"kind": "point", "position": [-39.5, 20.5, 60.0], "intensity": 0.5, "radius": 0}]);
    let (_, a) = shoot(&r, &mut s, plain(&cam, lamps_only(spot)));
    let (_, b) = shoot(&r, &mut s, plain(&cam, lamps_only(point)));
    let inside = (
        floor_byte(&a, &cam, -39.5, 30.5),
        floor_byte(&b, &cam, -39.5, 30.5),
    );
    assert!(inside.0[0] > 30.0, "{inside:?}");
    assert_eq!(
        inside.0, inside.1,
        "inside the full cone a spot is a point lamp"
    );
    let outside = (
        floor_byte(&a, &cam, -39.5, 50.5),
        floor_byte(&b, &cam, -39.5, 50.5),
    );
    assert_eq!(
        outside.0, [0.0; 3],
        "outside the cone the spot gives nothing"
    );
    assert!(
        outside.1[0] > 10.0,
        "the point lamp does reach there: {outside:?}"
    );
    // in the soft edge (between 16 and 20 degrees: 17.2 to 21.8 mm) it is between
    let edge = floor_byte(&a, &cam, -39.5, 20.5 + 19.5);
    let point_edge = floor_byte(&b, &cam, -39.5, 20.5 + 19.5);
    assert!(
        edge[0] > 0.0 && edge[0] < point_edge[0],
        "{edge:?} against {point_edge:?}"
    );
    // a spot that shines away from the floor lights nothing
    let away = json!([{"kind": "spot", "position": [-39.5, 20.5, 60.0], "target": [-39.5, 20.5, 120.0],
                       "intensity": 0.5, "cone_deg": 40, "radius": 0}]);
    let (_, c) = shoot(&r, &mut s, plain(&cam, lamps_only(away)));
    assert_eq!(floor_byte(&c, &cam, -39.5, 20.5), [0.0; 3]);
}

#[test]
fn a_bigger_lamp_makes_a_softer_shadow() {
    let dir = project("lampsoft");
    let (r, mut s) = setup(&dir);
    floating(&r, &mut s);
    let cam = slanted();
    // a lamp 100 mm over the plate casts its shadow straight below; the penumbra grows with
    // the lamp's radius: the distance from the plate (about 60 mm up to the floor) over the
    // distance to the lamp (60 mm from the plate) is 1, so it is about 2 * radius wide
    let mut across = |radius: f64| {
        let lamp = json!([{"kind": "point", "position": [55.0, 55.0, 100.0], "intensity": 1.0, "radius": radius}]);
        let mut a = plain(&cam, lamps_only(lamp));
        a["samples"] = json!(4);
        let (_, p) = shoot(&r, &mut s, a);
        let (_, row) = cam.project([0.0, 55.0, 0.0]);
        let y = row as u32;
        let vals: Vec<f64> = (0..p.w).map(|x| p.grey(x, y)).collect();
        let lit = vals.iter().cloned().fold(0.0, f64::max);
        let dark = vals.iter().cloned().fold(f64::MAX, f64::min);
        assert!(lit - dark > 20.0, "no shadow: {lit} {dark}");
        vals.iter()
            .filter(|g| **g > dark + 0.15 * (lit - dark) && **g < lit - 0.15 * (lit - dark))
            .count()
    };
    let hard = across(0.0);
    let soft = across(20.0);
    assert!(soft > hard + 6, "hard edge {hard} pixels, soft {soft}");
}

// ------------------------------------------------------------------ presets

#[test]
fn the_presets_change_the_picture_in_the_ways_their_names_say() {
    let dir = project("presets");
    let (r, mut s) = setup(&dir);
    floating(&r, &mut s);
    let cam = slanted();
    let mut shot = |c: &Ortho, l: Value| {
        let mut a = plain(c, l);
        a["samples"] = json!(4);
        shoot(&r, &mut s, a)
    };
    let grey = |m: [f64; 3]| (m[0] + m[1] + m[2]) / 3.0;
    let whole = |p: &Picture| grey(p.mean(0, p.w, 0, p.h));
    let day = shot(&cam, json!({"preset": "daylight"})).1;
    let studio = shot(&cam, json!({"preset": "studio"})).1;
    let night = shot(&cam, json!({"preset": "night"})).1;
    let overcast = shot(&cam, json!({"preset": "overcast"})).1;
    // the night is much darker than the day; the overcast one is about as bright as the day
    assert!(
        whole(&night) < 0.6 * whole(&day),
        "{} {}",
        whole(&night),
        whole(&day)
    );
    assert!(
        whole(&overcast) > 0.9 * whole(&day),
        "{} {}",
        whole(&overcast),
        whole(&day)
    );
    // the studio floor is a neutral grey (far from the plate red, green and blue are within
    // 4 bytes of each other) and darker than the daylight floor
    let (fx, fy) = cam.project([100.0, 10.0, 0.0]);
    let (f, d) = (
        studio.at(fx as u32, fy as u32),
        day.at(fx as u32, fy as u32),
    );
    assert!(
        (i32::from(f[0]) - i32::from(f[2])).abs() <= 4
            && (i32::from(f[0]) - i32::from(f[1])).abs() <= 4,
        "{f:?}"
    );
    assert!(f[0] < d[0], "{f:?} against {d:?}");
    // the sky: a level view sees the horizon in its corner. The night's is dark and blue, the
    // overcast one a pale grey
    let level = level();
    let mut sky = |l: Value| shot(&level, l).1.at(2, 2);
    let n = sky(json!({"preset": "night"}));
    assert!(n[2] > n[0] && n[2] < 60, "{n:?}");
    let o = sky(json!({"preset": "overcast"}));
    assert!(o[0] > 200 && o[0] < 240, "{o:?}");
    // the same sun in the same place: under daylight its shadow on the floor is a dark patch,
    // under the overcast preset (a very big, weak sun) the patch is far shallower: the depth is
    // the floor's brightness away from the shadow less its least brightness along the row
    let sun = json!({"azimuth_deg": 90, "elevation_deg": 30});
    let mut depth = |l: Value| {
        let p = shot(&cam, l).1;
        let row = cam.project([0.0, 55.0, 0.0]).1 as u32;
        let vals: Vec<f64> = (0..p.w).map(|x| p.grey(x, row)).collect();
        let lit = vals[p.w as usize - 5];
        lit - vals.iter().cloned().fold(f64::MAX, f64::min)
    };
    let day_depth = depth(json!({"preset": "daylight", "sun": sun}));
    let over_depth = depth(json!({"preset": "overcast", "sun": sun}));
    assert!(day_depth > 20.0, "daylight shadow depth {day_depth}");
    assert!(
        over_depth < 0.5 * day_depth,
        "overcast depth {over_depth} against daylight {day_depth}"
    );
}

#[test]
fn a_picture_with_no_lighting_asked_for_is_the_daylight_one_with_any_override_of_nothing() {
    let dir = project("nothing");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let args = json!({"width": 64, "height": 48, "samples": 2, "seed": 3});
    let (_, plain_pic) = shoot(&r, &mut s, args.clone());
    for l in [
        json!({}),
        json!({"preset": "daylight"}),
        json!({"preset": "Daylight "}),
        json!({"sun": {}}),
        json!({"exposure": 0, "sky_intensity": 1, "lights": []}),
        json!({"sun": {"intensity": 1}}),
    ] {
        let mut a = args.clone();
        a["lighting"] = l.clone();
        let (_, p) = shoot(&r, &mut s, a);
        assert_eq!(p.rgba, plain_pic.rgba, "{l}");
    }
    // while a real change does change it
    let mut a = args.clone();
    a["lighting"] = json!({"preset": "studio"});
    assert_ne!(shoot(&r, &mut s, a).1.rgba, plain_pic.rgba);
}

// ------------------------------------------------------------------ refusals

fn refused(lighting: Value, words: &[&str]) {
    let dir = project("refuse");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let path = dir.join("never.png");
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 16, "height": 12, "lighting": lighting, "path": path.display().to_string()}),
    );
    assert_eq!(v["ok"], json!(false), "{lighting} must be refused: {v}");
    assert_eq!(v["error"]["code"], "invalid_input", "{v}");
    let m = v["error"]["message"].as_str().unwrap().to_owned();
    for w in words {
        assert!(m.contains(w), "`{m}` must say `{w}` for {lighting}");
    }
    assert!(
        !path.exists(),
        "nothing may be written when the lighting is refused"
    );
}

#[test]
fn bad_lighting_is_refused_in_plain_words() {
    refused(
        json!({"preset": "disco"}),
        &[
            "preset",
            "daylight, studio, overcast, night or custom",
            "disco",
        ],
    );
    refused(json!({"exposure": 4.5}), &["exposure", "-4 to 4", "4.5"]);
    refused(json!({"exposure": -5}), &["exposure", "-5"]);
    refused(json!({"sky_intensity": 4.1}), &["sky_intensity", "0 to 4"]);
    refused(json!({"sky_intensity": -0.1}), &["sky_intensity"]);
    refused(
        json!({"sun": {"azimuth_deg": 361}}),
        &["azimuth_deg", "0 to 360", "361"],
    );
    refused(json!({"sun": {"azimuth_deg": -1}}), &["azimuth_deg"]);
    refused(
        json!({"sun": {"elevation_deg": 91}}),
        &["elevation_deg", "0 to 90"],
    );
    refused(json!({"sun": {"elevation_deg": -1}}), &["elevation_deg"]);
    refused(
        json!({"sun": {"intensity": 10.5}}),
        &["sun.intensity", "0 to 10"],
    );
    refused(json!({"sun": {"intensity": -1}}), &["sun.intensity"]);
    refused(json!({"sun": {"softness": 1.5}}), &["softness", "0 to 1"]);
    refused(
        json!({"sun": {"colour": [256, 0, 0]}}),
        &["sun.colour", "0 to 255"],
    );
    refused(json!({"sun": {"colour": [0, -1, 0]}}), &["sun.colour"]);
    let lamp = json!({"kind": "point", "position": [0, 0, 50]});
    refused(
        json!({"lights": [lamp, lamp, lamp, lamp, lamp]}),
        &["at most 4", "not 5"],
    );
    refused(
        json!({"lights": [{"kind": "laser", "position": [0, 0, 1]}]}),
        &["lights[0].kind", "point or spot", "laser"],
    );
    refused(
        json!({"lights": [{"kind": "spot", "position": [0, 0, 1]}]}),
        &["spot", "target"],
    );
    refused(
        json!({"lights": [{"kind": "spot", "position": [0, 0, 1], "target": [0, 0, 1]}]}),
        &["target", "same point"],
    );
    refused(
        json!({"lights": [{"kind": "point", "position": [0, 0, 1], "target": [0, 0, 0]}]}),
        &["point light", "target"],
    );
    refused(
        json!({"lights": [{"kind": "point", "position": [0, 0, 1], "cone_deg": 30}]}),
        &["cone_deg"],
    );
    refused(
        json!({"lights": [lamp, {"kind": "point", "position": [0, 0, 1], "intensity": 101}]}),
        &["lights[1].intensity", "0 to 100"],
    );
    refused(
        json!({"lights": [{"kind": "point", "position": [0, 0, 1], "radius": -1}]}),
        &["radius"],
    );
    refused(
        json!({"lights": [{"kind": "point", "position": [0, 0, 1], "colour": [0, 300, 0]}]}),
        &["lights[0].colour"],
    );
    refused(
        json!({"lights": [{"kind": "spot", "position": [0, 0, 1], "target": [0, 0, 0], "cone_deg": 200}]}),
        &["cone_deg", "1 to 179"],
    );
    refused(
        json!({"lights": [{"kind": "point", "position": [0, 0, 1e12]}]}),
        &["position"],
    );
    // a field that is not known
    refused(json!({"sunny": true}), &["sunny"]);
    // exactly four are fine
    let dir = project("four");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let l = json!({"kind": "point", "position": [0, 0, 50]});
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 16, "height": 12, "samples": 1, "lighting": {"lights": [l, l, l, l]}}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
}

#[test]
fn the_frames_of_an_animation_are_lit_as_asked() {
    let dir = project("frames");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let mean_of = |s: &mut Session, lighting: Value, name: &str| {
        let mut args = json!({"kind": "turntable", "frames": 2, "width": 48, "height": 36,
                              "directory": name});
        if !lighting.is_null() {
            args["lighting"] = lighting;
        }
        let v = run(&r, s, "view.render_animation", args);
        assert_eq!(v["ok"], json!(true), "{v}");
        let file = v["result"]["files"][0].as_str().unwrap().to_owned();
        let p = decode(&std::fs::read(file).unwrap());
        (v["result"]["lighting"].clone(), p.mean(0, p.w, 0, p.h))
    };
    let (day_report, day) = mean_of(&mut s, Value::Null, "day");
    let (night_report, night) = mean_of(&mut s, json!({"preset": "night"}), "night");
    assert_eq!(day_report["preset"], "daylight");
    assert_eq!(night_report["preset"], "night");
    assert!(
        night[0] + night[1] + night[2] < 0.7 * (day[0] + day[1] + day[2]),
        "{night:?} {day:?}"
    );
    // a bad request is refused before any frame is made
    let v = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "turntable", "frames": 2, "width": 16, "height": 12, "directory": "bad", "lighting": {"preset": "x"}}),
    );
    assert_eq!(v["error"]["code"], "invalid_input", "{v}");
    assert!(!dir.join("bad").exists());
}

#[test]
fn the_studio_rig_is_lit_as_its_recipe_says() {
    let dir = project("studio");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    // the recipe (module text of render_light): key 0.8 along unit(0.55 back - 0.45 right + up),
    // fill 0.3 along unit(0.6 back + 0.8 right + 0.35 up), rim 0.55 along
    // unit(-0.8 back + 0.35 right + 0.7 up), ambient 0.3, where back is level and from the
    // model to the viewer. The body is drawn in 214, 164, 40; no occlusion.
    let key_norm = (0.55f64 * 0.55 + 0.45 * 0.45 + 1.0).sqrt();
    let fill_norm = (0.6f64 * 0.6 + 0.8 * 0.8 + 0.35 * 0.35).sqrt();
    let rim_norm = (0.8f64 * 0.8 + 0.35 * 0.35 + 0.7 * 0.7).sqrt();
    let studio = json!({"preset": "studio"});
    // the top face, seen from above: only the heights of the lights matter
    let cam = down();
    let (_, p) = shoot(&r, &mut s, plain(&cam, studio.clone()));
    let (x, y) = cam.project([20.0, 20.0, 20.0]);
    let up = 0.3 + 0.8 * (1.0 / key_norm) + 0.3 * (0.35 / fill_norm) + 0.55 * (0.7 / rim_norm);
    let g = f64::from(p.at(x as u32, y as u32)[1]);
    assert!(
        (g - 164.0 * up).abs() <= 2.0,
        "top face green {g}, expected {}",
        164.0 * up
    );
    // with the sun's strength 0 the key, the fill and the rim are all off: only the ambient
    // light 0.3 is left
    let (_, p) = shoot(
        &r,
        &mut s,
        plain(&cam, json!({"preset": "studio", "sun": {"intensity": 0}})),
    );
    let g = f64::from(p.at(x as u32, y as u32)[1]);
    assert!(
        (g - 164.0 * 0.3).abs() <= 1.0,
        "ambient only: green {g}, expected {}",
        164.0 * 0.3
    );
    // the face towards the viewer, in a front view: the rim light shines from behind the model
    // and cannot touch it, the key and fill give 0.55 and 0.6 of their strength over their norms
    let front = json!({"width": 64, "height": 48, "samples": 1, "view": "front", "perspective": false,
        "ambient_occlusion": false, "reflections": false, "lighting": studio});
    let (_, p) = shoot(&r, &mut s, front);
    let g = f64::from(p.at(32, 24)[1]);
    let want = 164.0 * (0.3 + 0.8 * (0.55 / key_norm) + 0.3 * (0.6 / fill_norm));
    assert!(
        (g - want).abs() <= 2.0,
        "front face green {g}, expected {want}"
    );
}

#[test]
fn the_soft_presets_have_soft_shadows_and_the_night_lamp_is_warm() {
    let dir = project("softpresets");
    let (r, mut s) = setup(&dir);
    floating(&r, &mut s);
    let cam = slanted();
    // how deep the plate's shadow is along its row: the floor away from it less its darkest
    let mut depth = |lighting: Value| {
        let mut a = plain(&cam, lighting);
        a["samples"] = json!(4);
        let (_, p) = shoot(&r, &mut s, a);
        let row = cam.project([0.0, 55.0, 0.0]).1 as u32;
        let vals: Vec<f64> = (0..p.w).map(|x| p.grey(x, row)).collect();
        vals[p.w as usize - 5] - vals.iter().cloned().fold(f64::MAX, f64::min)
    };
    // the same sun with the preset's own size and with a point sun: a 10 mm plate against a
    // sun of radius 12 (studio) or 60 degrees (overcast), seen from 82 mm along the ray, leaves
    // a shadow that is mostly penumbra
    for (preset, share) in [("studio", 0.7), ("overcast", 0.3)] {
        let own = depth(json!({"preset": preset, "sun": {"azimuth_deg": 90, "elevation_deg": 30}}));
        let hard = depth(
            json!({"preset": preset, "sun": {"azimuth_deg": 90, "elevation_deg": 30, "softness": 0}}),
        );
        assert!(hard > 15.0, "{preset}: the hard shadow is only {hard} deep");
        assert!(
            own < share * hard,
            "{preset}: depth {own} against {hard} for a point sun"
        );
    }
}

#[test]
fn the_night_lamp_is_warm_and_the_answer_gives_a_lamps_default_radius() {
    let dir = project("night");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = down();
    let (res, p) = shoot(&r, &mut s, plain(&cam, json!({"preset": "night"})));
    // the lamp stands over (-10, -22): the centre of the box (20, 20, 10) less 0.5 and 0.7 of the
    // reference distance 60 in x and y, and 0.9 of it up. The floor under it is lit by the warm
    // lamp (red 1, blue 0.47 of its strength) on top of the bluish moonlight, which alone leaves
    // blue above red: so red must be well above blue there
    let lamp = &res["lighting"]["lights"][0];
    assert_eq!(lamp["position"], json!([-10.0, -22.0, 64.0]));
    let f = floor_byte(&p, &cam, -10.5, -21.5);
    assert!(f[0] > 100.0 && f[0] - f[2] > 20.0, "{f:?}");
    // a lamp with no radius given has 3 % of the reference distance (60 mm): 1.8
    let (res, _) = shoot(
        &r,
        &mut s,
        json!({"width": 16, "height": 12, "samples": 1,
               "lighting": {"lights": [{"kind": "point", "position": [0, 0, 50]}]}}),
    );
    assert!((res["lighting"]["lights"][0]["radius"].as_f64().unwrap() - 1.8).abs() < 1e-9);
}

#[test]
fn a_sun_given_only_a_height_or_only_a_direction_keeps_the_other_of_the_preset() {
    let dir = project("halfsun");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let say = |s: &mut Session, sun: Value| {
        let (res, _) = shoot(
            &r,
            s,
            json!({"width": 16, "height": 12, "samples": 1, "lighting": {"sun": sun}}),
        );
        let l = &res["lighting"]["sun"];
        (
            l["azimuth_deg"].as_f64().unwrap(),
            l["elevation_deg"].as_f64().unwrap(),
        )
    };
    let (az0, el0) = say(&mut s, json!({}));
    let (az, el) = say(&mut s, json!({"elevation_deg": 20}));
    assert!(
        (az - az0).abs() < 1e-9 && (el - 20.0).abs() < 1e-9,
        "{az} {el}"
    );
    let (az, el) = say(&mut s, json!({"azimuth_deg": 123}));
    assert!(
        (az - 123.0).abs() < 1e-9 && (el - el0).abs() < 1e-9,
        "{az} {el}"
    );
}

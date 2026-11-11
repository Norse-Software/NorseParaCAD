#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The `environment` option of `lighting` (F15.1b): a Radiance .hdr picture as the sky, read
//! from the project folder, checked against colours and angles worked out here.

use std::path::PathBuf;
use std::rc::Rc;

use base64::Engine;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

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
    let d = std::env::temp_dir().join(format!("sf-env-{label}-{}", std::process::id()));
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

/// RGBE bytes of a colour whose channels are all powers of two or zero times a mantissa: the
/// standard recipe.
fn rgbe(c: [f64; 3]) -> [u8; 4] {
    let m = c[0].max(c[1]).max(c[2]);
    let (mut e, mut f) = (0i32, m);
    while f >= 1.0 {
        f /= 2.0;
        e += 1;
    }
    while f < 0.5 {
        f *= 2.0;
        e -= 1;
    }
    let s = f * 256.0 / m;
    [
        (c[0] * s) as u8,
        (c[1] * s) as u8,
        (c[2] * s) as u8,
        (e + 128) as u8,
    ]
}

/// A flat .hdr file where `colour(column)` says what each column of the 64 x 32 map is.
fn write_hdr(dir: &std::path::Path, name: &str, colour: impl Fn(usize) -> [f64; 3]) {
    let mut b = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 32 +X 64\n".to_vec();
    for _row in 0..32 {
        for x in 0..64 {
            b.extend(rgbe(colour(x)));
        }
    }
    std::fs::write(dir.join(name), b).unwrap();
}

#[derive(Debug)]
struct Picture {
    w: u32,
    rgba: Vec<u8>,
}

impl Picture {
    fn at(&self, x: u32, y: u32) -> [f64; 3] {
        let i = ((y * self.w + x) * 4) as usize;
        [0, 1, 2].map(|k| f64::from(self.rgba[i + k]))
    }
}

fn render(
    r: &CommandRegistry,
    s: &mut Session,
    mut args: Value,
) -> Result<(Picture, Value), Value> {
    args["width"] = json!(64);
    args["height"] = json!(48);
    args["samples"] = json!(1);
    args["seed"] = json!(1);
    let v = run(r, s, "view.render_realistic", args);
    if v["ok"] != json!(true) {
        return Err(v);
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(v["result"]["image"]["data_base64"].as_str().unwrap())
        .unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    Ok((
        Picture {
            w: info.width,
            rgba: buf,
        },
        v["result"]["lighting"].clone(),
    ))
}

/// A camera at the side of the block looking away from it along -Y: it sees only the sky, at
/// compass angle -90 degrees (the middle of the left half of the map).
fn away() -> Value {
    json!({"eye": [20, -100, 10], "target": [20, -200, 10], "up": [0, 0, 1], "fov_deg": 20})
}

#[test]
fn the_sky_picture_is_what_the_camera_sees_and_it_turns_by_the_angle() {
    let dir = project("sky");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    // the left half of the map (compass angles from -180 to 0) is bright, the right half dark
    let bright = [0.8, 0.4, 0.2];
    let dark = [0.1, 0.1, 0.1];
    write_hdr(&dir, "split.hdr", |x| if x < 32 { bright } else { dark });
    let mut sees = |rotation: f64, intensity: f64| {
        let (p, used) = render(
            &r,
            &mut s,
            json!({"view": away(), "ground": false, "lighting": {
                "environment": {"path": "split.hdr", "rotation_deg": rotation, "intensity": intensity}}}),
        )
        .unwrap();
        (p.at(32, 24), used)
    };
    let close = |got: [f64; 3], want: [f64; 3]| {
        for k in 0..3 {
            assert!(
                (got[k] - want[k] * 255.0).abs() <= 3.0,
                "{got:?} against {want:?}"
            );
        }
    };
    let (p, used) = sees(0.0, 1.0);
    close(p, bright);
    assert_eq!(used["environment"]["rotation_deg"], json!(0.0));
    assert_eq!(used["environment"]["width"], json!(64));
    // the sky turns counter-clockwise: the view at -90 degrees now sees the sky from
    // (-90 - rotation). It stays in the bright half up to 90 degrees of turn, and leaves it after
    close(sees(80.0, 1.0).0, bright);
    close(sees(100.0, 1.0).0, dark);
    close(sees(180.0, 1.0).0, dark);
    close(sees(360.0, 1.0).0, bright);
    // intensity multiplies the light
    close(sees(0.0, 0.5).0, bright.map(|v| v * 0.5));
}

#[test]
fn a_constant_sky_lights_the_block_in_proportion_to_its_intensity() {
    let dir = project("lit");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    write_hdr(&dir, "flat.hdr", |_| [0.5, 0.5, 0.5]);
    // no sun, no fill: the sky alone lights the top of the block seen from above
    let mut top = |intensity: f64| {
        render(
            &r,
            &mut s,
            json!({"view": {"eye": [20, 20, 200], "target": [20, 20, 20], "up": [0, 1, 0], "ortho_height": 60},
                   "ground": false, "background": "white",
                   "lighting": {"sun": {"intensity": 0},
                       "environment": {"path": "flat.hdr", "intensity": intensity}}}),
        )
        .unwrap()
        .0
        .at(32, 24)
    };
    let (a, b) = (top(0.25), top(0.5));
    for k in 0..3 {
        assert!(a[k] > 0.0, "the sky should light the block: {a:?}");
        // the block's colour times the sky's light, with nothing above the top: twice the
        // light is twice the value, within the rounding of bytes
        assert!((b[k] - 2.0 * a[k]).abs() <= 2.0, "{a:?} {b:?}");
    }
    // the same sky lights the block with its own colour times 0.5 times the light: the block
    // is lit more with intensity 1 than 0.5 (check against the plain sky is not needed)
    let c = top(1.0);
    assert!(c[0] > b[0]);
}

#[test]
fn a_bad_sky_file_gives_a_plain_message() {
    let dir = project("bad");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    std::fs::write(dir.join("text.hdr"), "this is not a picture").unwrap();
    std::fs::write(dir.join("sky.exr"), "x").unwrap();
    let mut said = |env: Value| {
        let v = render(&r, &mut s, json!({"lighting": {"environment": env}})).unwrap_err();
        assert_eq!(v["ok"], json!(false), "{v}");
        v["error"]["message"].as_str().unwrap().to_owned()
    };
    let m = said(json!({"path": "missing.hdr"}));
    assert!(m.contains("could not open the sky picture"), "{m}");
    let m = said(json!({"path": "sky.exr"}));
    assert!(m.contains("must be a Radiance .hdr file"), "{m}");
    let m = said(json!({"path": "text.hdr"}));
    assert!(m.contains("not a usable Radiance .hdr file"), "{m}");
    write_hdr(&dir, "ok.hdr", |_| [1.0; 3]);
    let m = said(json!({"path": "ok.hdr", "intensity": 500}));
    assert!(m.contains("intensity must be from 0 to 100"), "{m}");
    let m = said(json!({"path": "ok.hdr", "rotation_deg": 1e9}));
    assert!(m.contains("rotation_deg must be from"), "{m}");
    let m = said(json!({"path": ""}));
    assert!(m.contains("path is empty"), "{m}");
    // an unknown field is refused, not ignored
    let v = render(
        &r,
        &mut s,
        json!({"lighting": {"environment": {"path": "ok.hdr", "gamma": 2}}}),
    )
    .unwrap_err();
    assert_eq!(v["ok"], json!(false));
}

#[test]
fn an_animation_takes_the_same_option() {
    let dir = project("anim");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    write_hdr(&dir, "flat.hdr", |_| [0.5; 3]);
    let v = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "turntable", "directory": "frames", "frames": 1, "width": 64, "height": 48,
               "lighting": {"environment": {"path": "flat.hdr"}}}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(dir.join("frames/frame_0001.png").exists());
    let v = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "turntable", "directory": "frames2", "frames": 1, "width": 64, "height": 48,
               "lighting": {"environment": {"path": "missing.hdr"}}}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
}

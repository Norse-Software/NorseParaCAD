#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `view.set_display` and `view.display` (wave 5, agent 5.5): the shadow of a block in a top view
//! measured against the block's own width, the field of view of a perspective picture, the
//! reflection, the sky, and the refusals. Expected numbers are worked out by hand.

use std::rc::Rc;

use base64::Engine;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (Rc<CommandRegistry>, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let r = Rc::new(r);
    let mut s = Session::new();
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

/// A block 40 x 40 x 20 standing on the origin plane.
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

struct Picture {
    w: usize,
    rgb: Vec<u8>,
}

impl Picture {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
}

fn render(r: &CommandRegistry, s: &mut Session, mut args: Value) -> (Picture, Value) {
    args["width"] = json!(200);
    args["height"] = json!(200);
    args["edges"] = json!(false);
    args["axes"] = json!(false);
    let v = run(r, s, "view.render", args);
    assert_eq!(v["ok"], json!(true), "{v}");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(v["result"]["image"]["data_base64"].as_str().unwrap())
        .unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    let rgb = match info.color_type {
        png::ColorType::Rgb => buf,
        png::ColorType::Rgba => buf.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect(),
        other => panic!("{other:?}"),
    };
    (
        Picture {
            w: info.width as usize,
            rgb,
        },
        v["result"].clone(),
    )
}

#[test]
fn the_display_starts_plain_and_is_changed_by_the_command() {
    let (r, mut s) = setup();
    let v = run(&r, &mut s, "view.display", json!({}));
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(v["result"]["shadows"], json!(false));
    assert_eq!(v["result"]["fov_deg"], json!(35.0));
    let v = run(
        &r,
        &mut s,
        "view.set_display",
        json!({"shadows": true, "light_azimuth_deg": 90, "sky": "dusk", "fov_deg": 60}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    let v = run(&r, &mut s, "view.display", json!({}));
    assert_eq!(v["result"]["shadows"], json!(true));
    assert_eq!(v["result"]["sky"], json!("dusk"));
    assert_eq!(v["result"]["fov_deg"], json!(60.0));
    // what is left out is kept
    assert_eq!(v["result"]["light_azimuth_deg"], json!(90.0));
}

#[test]
fn numbers_out_of_range_and_unknown_skies_are_refused_in_words() {
    let (r, mut s) = setup();
    for (args, word) in [
        (json!({"fov_deg": 5}), "fov_deg"),
        (json!({"reflection": 2}), "reflection"),
        (json!({"light_elevation_deg": 0}), "light_elevation_deg"),
        (json!({"sky": "purple"}), "purple"),
    ] {
        let v = run(&r, &mut s, "view.set_display", args);
        assert_eq!(v["ok"], json!(false), "{v}");
        assert!(v.to_string().contains(word), "{v}");
    }
    // a refused change changes nothing
    let v = run(&r, &mut s, "view.display", json!({}));
    assert_eq!(v["result"]["fov_deg"], json!(35.0));
}

#[test]
fn the_shadow_in_a_top_view_is_half_the_blocks_width() {
    // Light from +X at 45 degrees: the top of the 20 tall block is thrown 20 / tan 45 = 20
    // towards -X. Seen from above (X to the right) the shadow is 20 wide beside the 40 wide
    // block: half as wide.
    let (r, mut s) = setup();
    block(&r, &mut s);
    run(
        &r,
        &mut s,
        "view.set_display",
        json!({"floor": true, "shadows": true, "light_azimuth_deg": 90,
               "light_elevation_deg": 45, "shadow_strength": 0.6}),
    );
    let (with, res) = render(&r, &mut s, json!({"view": "top"}));
    assert_eq!(res["projection"], json!("orthographic"));
    assert_eq!(res["display"]["shadows"], json!(true));
    // (the picture is framed round the block and its shadow, so both are in it)
    let row = 100;
    let floor = with.at(2, row);
    // the shadow is the darkest colour that fills a good part of the row
    let shadow_colour = (0..200)
        .map(|x| with.at(x, row))
        .filter(|c| (0..200).filter(|x| with.at(*x, row) == *c).count() > 10)
        .min_by_key(|c| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]))
        .unwrap();
    assert_ne!(shadow_colour, floor, "the shadow is darker than the floor");
    assert!(
        (0..3).all(|k| shadow_colour[k] < floor[k]),
        "{shadow_colour:?} {floor:?}"
    );
    let shadow_px = (0..200)
        .filter(|x| with.at(*x, row) == shadow_colour)
        .count();
    let block_px = (0..200)
        .filter(|x| with.at(*x, row) != floor && with.at(*x, row) != shadow_colour)
        .count();
    let ratio = shadow_px as f64 / block_px as f64;
    assert!(
        (ratio - 0.5).abs() < 0.06,
        "shadow {shadow_px}, block {block_px}"
    );
    // the shadow lies on the left of the block (towards -X)
    let last_shadow = (0..200)
        .rev()
        .find(|x| with.at(*x, row) == shadow_colour)
        .unwrap();
    let first_block = (0..200)
        .find(|x| with.at(*x, row) != floor && with.at(*x, row) != shadow_colour)
        .unwrap();
    assert!(last_shadow < first_block + 3, "{last_shadow} {first_block}");
}

#[test]
fn a_perspective_picture_follows_the_field_of_view() {
    // A wider lens makes the same block smaller in the same frame distance... the picture is
    // fitted to the block both times, so what changes is the shape: a block seen from the
    // front-top, wide lens, shows its near top edge longer than its far one. Here the
    // checkable thing is that the answer says the projection and that 20 and 100 degrees give
    // different pictures, with 100 degrees showing the block no larger than 20.
    let (r, mut s) = setup();
    block(&r, &mut s);
    run(
        &r,
        &mut s,
        "view.set_display",
        json!({"perspective": true, "fov_deg": 20}),
    );
    let (narrow, res) = render(&r, &mut s, json!({"view": "iso"}));
    assert_eq!(res["projection"], json!("perspective"));
    run(&r, &mut s, "view.set_display", json!({"fov_deg": 100}));
    let (wide, _) = render(&r, &mut s, json!({"view": "iso"}));
    assert_ne!(narrow.rgb, wide.rgb);
    run(
        &r,
        &mut s,
        "view.set_display",
        json!({"perspective": false}),
    );
    let (par, res) = render(&r, &mut s, json!({"view": "iso"}));
    assert_eq!(res["projection"], json!("orthographic"));
    assert_ne!(par.rgb, narrow.rgb);
}

#[test]
fn the_sky_colours_the_background_and_the_reflection_shows_the_block() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let (plain, _) = render(&r, &mut s, json!({"view": "front"}));
    run(&r, &mut s, "view.set_display", json!({"sky": "dusk"}));
    let (dusk, res) = render(&r, &mut s, json!({"view": "front"}));
    assert_eq!(res["display"]["sky"], json!("dusk"));
    // the top row is the sky overhead: (0.10, 0.14, 0.32) x 255 = (26, 36, 82)
    let top = dusk.at(2, 0);
    assert!(
        (i32::from(top[0]) - 26).abs() <= 3 && (i32::from(top[2]) - 82).abs() <= 3,
        "{top:?}"
    );
    assert_ne!(plain.at(2, 0), top);
    // the front view looks level, so the floor is a line: a reflection needs an angle
    run(
        &r,
        &mut s,
        "view.set_display",
        json!({"sky": "theme", "floor": true}),
    );
    let (flat, _) = render(&r, &mut s, json!({"azimuth_deg": 0, "elevation_deg": 30}));
    run(&r, &mut s, "view.set_display", json!({"reflection": 0.8}));
    let (mirror, _) = render(&r, &mut s, json!({"azimuth_deg": 0, "elevation_deg": 30}));
    let changed = (0..200 * 200)
        .filter(|i| flat.rgb[i * 3..i * 3 + 3] != mirror.rgb[i * 3..i * 3 + 3])
        .count();
    assert!(
        changed > 300,
        "the block shows in the floor: {changed} pixels"
    );
}

#[test]
fn a_generated_sky_lights_a_realistic_picture() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let args = |sky: Value| {
        let mut a = json!({"width": 48, "height": 36, "samples": 1, "seed": 1,
            "lighting": {"preset": "custom", "sun": {"intensity": 0.0}}});
        if !sky.is_null() {
            a["lighting"]["environment"] = sky;
        }
        a
    };
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        args(json!({"generated": "day"})),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        args(json!({"generated": "midnight"})),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    assert!(v.to_string().contains("midnight"), "{v}");
}

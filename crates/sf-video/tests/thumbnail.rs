#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The automatic thumbnail (F15.3): picking the still, cutting and scaling, the text layout, the
//! contrast plate, and the files (PNG decoded with the `png` crate, JPG with `zune-jpeg`). Every
//! expected number is worked out by hand in the comment beside it.

mod common;

use common::scratch;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_video::thumbnail::{
    Pick, Rgba, ThumbnailOptions, blend, busyness, candidates, choose_plate, compose, contain_box,
    contrast_ratio, cover_crop, fit_still, layout_text, pick_frame, relative_luminance, resample,
};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// A picture whose columns are given colours, `h` rows high.
fn columns(cols: &[[u8; 3]], h: u32) -> Rgba {
    let mut img = Rgba::filled(cols.len() as u32, h, [0, 0, 0]);
    for y in 0..h {
        for (x, c) in cols.iter().enumerate() {
            img.set_rgb(x as u32, y, *c);
        }
    }
    img
}

/// Left half one colour, right half another.
fn halves(w: u32, h: u32, left: [u8; 3], right: [u8; 3]) -> Rgba {
    let mut img = Rgba::filled(w, h, right);
    for y in 0..h {
        for x in 0..w / 2 {
            img.set_rgb(x, y, left);
        }
    }
    img
}

/// Decode a PNG file to (width, height, RGB rows).
fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    let ch = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        other => panic!("unexpected colour type {other:?}"),
    };
    let mut rgb = Vec::new();
    for px in buf[..info.buffer_size()].chunks_exact(ch) {
        rgb.extend_from_slice(&px[..3]);
    }
    (info.width, info.height, rgb)
}

fn px(rgb: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 3) as usize;
    [rgb[i], rgb[i + 1], rgb[i + 2]]
}

struct Rig {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: PathBuf,
}

fn rig(label: &str) -> Rig {
    let dir = scratch(label);
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_video::commands::register(&mut r);
    let r = Rc::new(r);
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    Rig { r, s, dir }
}

impl Rig {
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }
    fn write_png(&self, rel: &str, img: &Rgba) {
        let p = self.dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, img.to_png().unwrap()).unwrap();
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ------------------------------------------------------------------ scaling

#[test]
fn cover_cuts_evenly_and_keeps_the_middle() {
    // 800 x 200 into 200 x 100: the still is wider (800/200 = 4 > 2), so the full height (200)
    // and a width of 200 · 200/100 = 400, centred: x from (800 − 400)/2 = 200.
    assert_eq!(cover_crop(800, 200, 200, 100), (200.0, 0.0, 400.0, 200.0));
    // 100 x 400 into 100 x 100: full width, height 100, y from 150.
    assert_eq!(cover_crop(100, 400, 100, 100), (0.0, 150.0, 100.0, 100.0));
    // thirds red | green | blue (200 | 400 | 200 columns): the kept middle is all green
    let mut cols = vec![[255, 0, 0]; 200];
    cols.extend(vec![[0, 255, 0]; 400]);
    cols.extend(vec![[0, 0, 255]; 200]);
    let src = columns(&cols, 200);
    let (out, crop) = fit_still(&src, 200, 100, sf_video::thumbnail::Fit::Cover);
    assert_eq!(crop, (200.0, 0.0, 400.0, 200.0));
    for y in [0, 50, 99] {
        for x in [0, 1, 100, 198, 199] {
            assert_eq!(out.rgb(x, y), [0, 255, 0], "({x}, {y})");
        }
    }
}

#[test]
fn shrinking_averages_and_growing_is_linear() {
    // 4 columns 0, 100, 200, 250 shrunk to 2: (0 + 100)/2 = 50 and (200 + 250)/2 = 225
    let src = columns(&[[0; 3], [100; 3], [200; 3], [250; 3]], 2);
    let out = resample(&src, (0.0, 0.0, 4.0, 2.0), 2, 1);
    assert_eq!(out.rgb(0, 0), [50; 3]);
    assert_eq!(out.rgb(1, 0), [225; 3]);
    // 3 columns 0, 90, 180 shrunk to 2: each output covers 1.5 columns:
    // (0 · 1 + 90 · 0.5)/1.5 = 30 and (90 · 0.5 + 180 · 1)/1.5 = 150
    let src = columns(&[[0; 3], [90; 3], [180; 3]], 1);
    let out = resample(&src, (0.0, 0.0, 3.0, 1.0), 2, 1);
    assert_eq!(out.rgb(0, 0), [30; 3]);
    assert_eq!(out.rgb(1, 0), [150; 3]);
    // 2 columns 0, 200 grown to 4: sample points (i + 0.5)/2 − 0.5 = −0.25, 0.25, 0.75, 1.25,
    // held inside [0, 1]: 0, 0.25, 0.75, 1 → 0, 50, 150, 200
    let src = columns(&[[0; 3], [200; 3]], 1);
    let out = resample(&src, (0.0, 0.0, 2.0, 1.0), 4, 1);
    let row: Vec<u8> = (0..4).map(|x| out.rgb(x, 0)[0]).collect();
    assert_eq!(row, vec![0, 50, 150, 200]);
}

#[test]
fn contain_keeps_the_whole_still_on_black() {
    // 100 x 100 into 200 x 100: scale min(2, 1) = 1, so 100 x 100 at x = 50
    assert_eq!(contain_box(100, 100, 200, 100), (50, 0, 100, 100));
    let src = Rgba::filled(100, 100, [255, 255, 255]);
    let (out, _) = fit_still(&src, 200, 100, sf_video::thumbnail::Fit::Contain);
    assert_eq!(out.rgb(10, 50), [0, 0, 0]);
    assert_eq!(out.rgb(49, 50), [0, 0, 0]);
    assert_eq!(out.rgb(50, 50), [255, 255, 255]);
    assert_eq!(out.rgb(149, 50), [255, 255, 255]);
    assert_eq!(out.rgb(150, 50), [0, 0, 0]);
}

// ------------------------------------------------------------------ picking

#[test]
fn busiest_is_the_picture_whose_brightness_varies_most() {
    // one colour: no spread at all
    assert_eq!(busyness(&Rgba::filled(20, 10, [128, 128, 128])), 0.0);
    // half black, half white: luma 0 and 255, mean 127.5, every pixel 127.5 away
    let b = busyness(&halves(20, 10, [0; 3], [255; 3]));
    assert!((b - 127.5).abs() < 1e-9, "{b}");
    // pure green has luma 0.7152 · 255 = 182.376; half black, half green: spread 91.188
    let b = busyness(&halves(20, 10, [0; 3], [0, 255, 0]));
    assert!((b - 91.188).abs() < 1e-9, "{b}");
    // the choice among numbers 1..=4 with the third the busiest
    let scores = [0.0, 10.0, 127.5, 50.0];
    let pick = |p| pick_frame(p, 1, 4, |n| Ok(scores[(n - 1) as usize])).unwrap();
    assert_eq!(pick(Pick::Busiest), 3);
    // middle: 1 + (4 − 1)/2 = 1 + 1 = 2 (rounded down)
    assert_eq!(pick(Pick::Middle), 2);
    assert_eq!(pick(Pick::First), 1);
    // a tie goes to the earliest
    let tie = pick_frame(Pick::Busiest, 1, 3, |_| Ok(5.0)).unwrap();
    assert_eq!(tie, 1);
}

#[test]
fn many_pictures_are_sampled_evenly() {
    // 24 or fewer: all of them
    assert_eq!(candidates(5, 3), vec![5, 6, 7]);
    // 100 from 1: 1 + round(i · 99/23): i = 1 → round(4.304) = 4 → 5; i = 2 → round(8.609) = 9
    // → 10; i = 3 → round(12.913) = 13 → 14; i = 23 → 99 → 100
    let c = candidates(1, 100);
    assert_eq!(c.len(), 24);
    assert_eq!(&c[..4], &[1, 5, 10, 14]);
    assert_eq!(*c.last().unwrap(), 100);
}

#[test]
fn the_command_picks_the_busiest_picture_of_a_folder() {
    let mut r = rig("thumb-pick");
    // pictures 1, 2, 4 one colour; 3 half black, half white
    r.write_png("frames/frame_0001.png", &Rgba::filled(32, 18, [90, 90, 90]));
    r.write_png(
        "frames/frame_0002.png",
        &Rgba::filled(32, 18, [200, 200, 200]),
    );
    r.write_png("frames/frame_0003.png", &halves(32, 18, [0; 3], [255; 3]));
    r.write_png("frames/frame_0004.png", &Rgba::filled(32, 18, [10, 10, 10]));
    let v = r.ok(
        "video.thumbnail",
        json!({"frames_dir": "frames", "output": "t.png", "width": 64, "height": 36}),
    );
    assert_eq!(v["frame"], json!(3));
    let v = r.ok(
        "video.thumbnail",
        json!({"frames_dir": "frames", "output": "t.png", "width": 64, "height": 36,
               "pick": "middle", "overwrite": true}),
    );
    assert_eq!(v["frame"], json!(2));
    // the middle picture is grey 200 everywhere (no title): every pixel is 200
    let (w, h, rgb) = decode_png(&r.dir.join("t.png"));
    assert_eq!((w, h), (64, 36));
    assert!(rgb.iter().all(|c| *c == 200));
    // a picture number that is not there
    let v = r.call(
        "video.thumbnail",
        json!({"frames_dir": "frames", "output": "u.png", "frame": 9}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
}

// ------------------------------------------------------------------ contrast

#[test]
fn luminance_and_contrast_follow_the_wcag_formula() {
    assert_eq!(relative_luminance([255, 255, 255]), 1.0);
    assert_eq!(relative_luminance([0, 0, 0]), 0.0);
    // 128: s = 0.50196, ((s + 0.055)/1.055)^2.4 = 0.527929^2.4 = 0.215861
    assert!((relative_luminance([128; 3]) - 0.215861).abs() < 1e-6);
    // 10 is below the knee: 10/255/12.92 = 0.0030353
    assert!((relative_luminance([10; 3]) - 0.0030353).abs() < 1e-6);
    assert_eq!(contrast_ratio(1.0, 0.0), 21.0);
    assert_eq!(contrast_ratio(0.0, 1.0), 21.0);
    // blending: 255 · 0.45 + 0 · 0.55 = 114.75 → 115
    assert_eq!(blend(255, 0, 0.55), 115);
    assert_eq!(blend(0, 255, 0.5), 128);
}

#[test]
fn the_plate_is_the_clearest_that_gives_the_contrast() {
    // grey 128 alone: white text gives 1.05/0.265861 = 3.949, black 0.265861/0.05 = 5.317:
    // black text, no plate
    let grey = vec![[128u8; 3]; 10];
    let c = choose_plate(&grey, None, 4.5);
    assert_eq!(c.text, [0, 0, 0]);
    assert_eq!(c.alpha, 0.0);
    assert!((c.contrast - 5.3172).abs() < 1e-3, "{}", c.contrast);
    // black and white behind the text: both colours reach only 1, white wins the tie, plate
    // black. The white pixels must get L ≤ 1.05/4.5 − 0.05 = 0.183333, that is sRGB ≤ 118.65,
    // so 255 · (1 − a) ≤ 118.65 → a ≥ 0.5347 → the step 0.55 (0.50 gives 128 and 3.949).
    // At 0.55 white becomes round(114.75) = 115: L = ((115/255 + 0.055)/1.055)^2.4 = 0.171441
    // and the contrast 1.05/0.221441 = 4.7417.
    let mixed = vec![[0u8; 3], [255u8; 3]];
    let c = choose_plate(&mixed, None, 4.5);
    assert_eq!(c.text, [255, 255, 255]);
    assert_eq!(c.plate, [0, 0, 0]);
    assert!((c.alpha - 0.55).abs() < 1e-12, "{}", c.alpha);
    assert!((c.contrast - 4.7417).abs() < 1e-3, "{}", c.contrast);
    // a higher demand needs more plate: 7 → L ≤ 1.05/7 − 0.05 = 0.1, sRGB ≤ 89.04; at 0.65
    // white becomes round(255 · 0.35) = round(89.25) = 89: L = 0.099899 and 1.05/0.149899 =
    // 7.0047 ≥ 7; at 0.60 it is 102, too light
    let c = choose_plate(&mixed, None, 7.0);
    assert!((c.alpha - 0.65).abs() < 1e-12, "{}", c.alpha);
    // a given mid-grey text can never reach 21: full plate and the best it gets
    let c = choose_plate(&mixed, Some([128, 128, 128]), 21.0);
    assert_eq!(c.alpha, 1.0);
    assert!(c.contrast < 21.0);
}

// ------------------------------------------------------------------ layout

#[test]
fn the_text_sits_inside_the_safe_area() {
    // 1280 x 720, margin 0.05: mx = 64, my = 36; capitals 0.1 · 720 = 72 px; pad 0.4 · 72 = 28.8
    let l = layout_text(
        "Gearbox",
        "",
        1280,
        720,
        0.05,
        0.1,
        sf_video::thumbnail::TextPosition::Bottom,
    );
    assert_eq!(l.safe, [64, 36, 1216, 684]);
    assert!((l.title_cap_px - 72.0).abs() < 1e-9);
    assert!((l.pad - 28.8).abs() < 1e-9);
    assert_eq!(l.lines.len(), 1);
    // the plate's lower edge on the lower safe margin, 720 − 36 = 684
    assert_eq!(l.plate[3], 684);
    // the line is centred: x = (1280 − width)/2
    let line = &l.lines[0];
    assert!((line.x - (1280.0 - line.width) / 2.0).abs() < 1e-9);
    assert!(line.x >= 64.0 && line.x + line.width <= 1216.0);
    // top: the plate's upper edge on 36
    let t = layout_text(
        "Gearbox",
        "",
        1280,
        720,
        0.05,
        0.1,
        sf_video::thumbnail::TextPosition::Top,
    );
    assert_eq!(t.plate[1], 36);
    // a long title is split in two lines, each inside the safe width
    let long = layout_text(
        "A rather long title for a very small thumbnail picture of a gearbox",
        "Part two",
        640,
        360,
        0.05,
        0.12,
        sf_video::thumbnail::TextPosition::Bottom,
    );
    assert_eq!(long.lines.len(), 3, "{:?}", long.lines);
    for l in &long.lines {
        assert!(l.x >= 32.0 - 1e-9 && l.x + l.width <= 608.0 + 1e-9, "{l:?}");
    }
    assert!(
        long.plate[1] >= 18 && long.plate[3] <= 342,
        "{:?}",
        long.plate
    );
}

#[test]
fn text_on_black_and_white_gets_a_plate_and_differs_from_it() {
    // left half white, right half black: the centred title straddles both
    let src = halves(320, 180, [255; 3], [0; 3]);
    let mut o = ThumbnailOptions::from_frames("x", "t.png");
    o.width = 320;
    o.height = 180;
    o.title = "HELLO".to_owned();
    let (img, rep) = compose(&src, &o).unwrap();
    assert_eq!(rep.text_colour, "#ffffff");
    assert_eq!(rep.plate_colour, "#000000");
    assert!((rep.plate_alpha - 0.55).abs() < 1e-12);
    let [x0, y0, x1, y1] = rep.layout.plate;
    assert!(x0 < 160 && x1 > 160, "{:?}", rep.layout.plate);
    // inside the plate, left of the text: white made 115; right of the text: black stays 0
    let tb = rep.layout.text_box;
    let left = (x0 + tb[0] as u32) / 2;
    let right = (x1 + tb[2] as u32) / 2;
    let mid_y = (y0 + y1) / 2;
    assert_eq!(img.rgb(left, mid_y), [115; 3]);
    assert_eq!(img.rgb(right, mid_y), [0; 3]);
    // outside the plate the still is untouched
    assert_eq!(img.rgb(2, 2), [255; 3]);
    assert_eq!(img.rgb(317, 2), [0; 3]);
    // in the text box over the black half there are white letter pixels
    let mut lit = 0;
    for y in tb[1] as u32..tb[3] as u32 {
        for x in 161..tb[2] as u32 {
            if img.rgb(x, y)[0] > 200 {
                lit += 1;
            }
        }
    }
    assert!(lit > 50, "{lit} letter pixels");
}

// ------------------------------------------------------------------ files

#[test]
fn png_and_jpg_files_have_the_asked_size_and_text() {
    let mut r = rig("thumb-files");
    r.write_png("still.png", &Rgba::filled(160, 90, [128, 128, 128]));
    let v = r.ok(
        "video.thumbnail",
        json!({"image": "still.png", "output": "t.png", "width": 320, "height": 180,
               "title": "Gearbox"}),
    );
    // grey 128: black text (5.32 against 3.95 for white), no plate
    assert_eq!(v["text_colour"], json!("#000000"));
    assert_eq!(v["plate_alpha"], json!(0.0));
    let (w, h, rgb) = decode_png(&r.dir.join("t.png"));
    assert_eq!((w, h), (320, 180));
    // outside the text box everything is the still
    assert_eq!(px(&rgb, w, 3, 3), [128; 3]);
    assert_eq!(px(&rgb, w, 316, 176), [128; 3]);
    // inside it, dark letter pixels
    let tb: Vec<f64> = serde_json::from_value(v["text_box"].clone()).unwrap();
    let mut dark = 0;
    for y in tb[1] as u32..tb[3] as u32 {
        for x in tb[0] as u32..tb[2] as u32 {
            if px(&rgb, w, x, y)[0] < 60 {
                dark += 1;
            }
        }
    }
    assert!(dark > 100, "{dark}");
    // JPG at 64 x 36 (scale 0.4)
    let v = r.ok(
        "video.thumbnail",
        json!({"image": "still.png", "output": "t.jpg", "width": 64, "height": 36,
               "quality": 95}),
    );
    assert_eq!(v["format"], json!("jpg"));
    let bytes = std::fs::read(r.dir.join("t.jpg")).unwrap();
    let mut d = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    let pixels = d.decode().unwrap();
    let info = d.info().unwrap();
    assert_eq!((info.width, info.height), (64, 36));
    assert!(pixels.iter().all(|c| c.abs_diff(128) <= 3));
    // existing file, bad ending, two sources
    let v = r.call(
        "video.thumbnail",
        json!({"image": "still.png", "output": "t.png"}),
    );
    assert_eq!(v["error"]["code"], json!("output_exists"), "{v}");
    let v = r.call(
        "video.thumbnail",
        json!({"image": "still.png", "output": "t.gif"}),
    );
    assert_eq!(v["ok"], json!(false));
    let v = r.call(
        "video.thumbnail",
        json!({"image": "still.png", "frames_dir": "f", "output": "v.png"}),
    );
    assert_eq!(v["ok"], json!(false));
}

#[test]
fn the_sidecar_names_the_thumbnail() {
    let mut r = rig("thumb-sidecar");
    r.write_png("still.png", &Rgba::filled(32, 18, [20, 40, 60]));
    let v = r.ok(
        "video.thumbnail",
        json!({"image": "still.png", "output": "film.thumb.png", "width": 64, "height": 36,
               "title": "Gearbox", "sidecar_for": "film.mp4"}),
    );
    let side: Value =
        serde_json::from_str(&std::fs::read_to_string(r.dir.join("film.publish.json")).unwrap())
            .unwrap();
    assert_eq!(side["thumbnail"], json!("film.thumb.png"));
    assert_eq!(side["video"], json!("film.mp4"));
    assert_eq!(
        v["sidecar"],
        json!(r.dir.join("film.publish.json").display().to_string())
    );
}

#[test]
fn a_still_from_a_real_film() {
    let ok = std::process::Command::new(sf_video::ffmpeg_program())
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("NOTE: ffmpeg is not installed, so this test is skipped.");
        return;
    }
    let mut r = rig("thumb-film");
    // 10 pictures at 10 a second: 0.0 s to 0.4 s red, 0.5 s to 0.9 s blue
    for k in 1..=10u32 {
        let c = if k <= 5 { [220, 0, 0] } else { [0, 0, 220] };
        r.write_png(
            &format!("frames/frame_{k:04}.png"),
            &Rgba::filled(32, 32, c),
        );
    }
    r.ok(
        "video.encode",
        json!({"frames_dir": "frames", "output": "film.mkv", "fps": 10, "codec": "h264",
               "crf": 0}),
    );
    let v = r.ok(
        "video.thumbnail",
        json!({"video": "film.mkv", "time": 0.75, "output": "t.png", "width": 32,
               "height": 32}),
    );
    assert_eq!(
        v["source"],
        json!(r.dir.join("film.mkv").display().to_string())
    );
    let (w, h, rgb) = decode_png(&r.dir.join("t.png"));
    assert_eq!((w, h), (32, 32));
    let c = px(&rgb, w, 16, 16);
    // blue, allowing for the colour conversion of the film
    assert!(c[2] > 180 && c[0] < 40, "{c:?}");
    // a time past the end
    let v = r.call(
        "video.thumbnail",
        json!({"video": "film.mkv", "time": 30, "output": "u.png"}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
}

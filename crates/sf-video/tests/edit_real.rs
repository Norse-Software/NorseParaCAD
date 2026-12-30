#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Clip editing with the REAL ffmpeg: tiny clips (64 x 48, 10 pictures a second, at most a few
//! seconds) are made with ffmpeg's own colour sources, edited with `video.edit_render`, and the
//! result is read back on its own: ffprobe counts the pictures and gives the lengths, and single
//! pictures are decoded to RGB to check colours at known places. Skipped (with a note) when
//! ffmpeg is not installed.

mod common;

use common::{png, scratch};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_video::commands::register;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

const W: u32 = 64;
const H: u32 = 48;

fn have_ffmpeg() -> bool {
    let ok = Command::new(sf_video::ffmpeg_program())
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
        && Command::new(sf_video::ffprobe_program())
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("NOTE: ffmpeg or ffprobe is not installed, so this test is skipped.");
    }
    ok
}

struct Rig {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig(label: &str) -> Rig {
    let dir = scratch(label);
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    register(&mut r);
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
    /// A clip of solid colours one after the other (`(rgb, seconds)`), 10 pictures a second,
    /// with a 440 Hz tone when `sound`.
    fn clip(&self, name: &str, parts: &[([u8; 3], f64)], sound: bool) -> String {
        let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y"]
            .map(str::to_owned)
            .to_vec();
        let mut total = 0.0;
        for (c, d) in parts {
            a.extend([
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                format!(
                    "color=c=0x{:02x}{:02x}{:02x}:s={W}x{H}:r=10:d={d}",
                    c[0], c[1], c[2]
                ),
            ]);
            total += d;
        }
        let n = parts.len();
        if sound {
            a.extend([
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                format!("sine=frequency=440:sample_rate=48000:duration={total}"),
            ]);
        }
        let labels: String = (0..n).map(|i| format!("[{i}:v]")).collect();
        a.extend([
            "-filter_complex".into(),
            format!("{labels}concat=n={n}:v=1:a=0[v]"),
            "-map".into(),
            "[v]".into(),
        ]);
        if sound {
            a.extend(["-map".into(), format!("{n}:a"), "-c:a".into(), "aac".into()]);
        }
        a.extend(["-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"].map(str::to_owned));
        a.push(self.dir.join(name).display().to_string());
        let o = Command::new(sf_video::ffmpeg_program())
            .args(&a)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        name.to_owned()
    }
    fn render(&mut self, mut args: Value) -> Value {
        if args.get("fps").is_none() {
            args["fps"] = json!(10);
        }
        if args.get("crf").is_none() {
            args["crf"] = json!(0);
        }
        self.ok("video.edit_render", args)
    }
    fn path(&self, f: &str) -> PathBuf {
        self.dir.join(f)
    }
}

/// ffprobe, read independently of the crate: pictures counted by decoding, and the length of a
/// stream (`v` or `a`).
fn count_frames(f: &Path) -> u64 {
    let o = Command::new(sf_video::ffprobe_program())
        .args([
            "-v",
            "error",
            "-count_frames",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=nb_read_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(f)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap()
}

fn stream_duration(f: &Path, kind: &str) -> Option<f64> {
    let o = Command::new(sf_video::ffprobe_program())
        .args([
            "-v",
            "error",
            "-select_streams",
            &format!("{kind}:0"),
            "-show_entries",
            "stream=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(f)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().ok()
}

/// Picture `n` of a film as RGB bytes, decoded by ffmpeg.
fn frame(f: &Path, n: u32) -> Vec<u8> {
    let o = Command::new(sf_video::ffmpeg_program())
        .args(["-v", "error", "-i"])
        .arg(f)
        .args([
            "-vf",
            &format!("select=eq(n\\,{n})"),
            "-fps_mode",
            "passthrough",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert_eq!(
        o.stdout.len(),
        (W * H * 3) as usize,
        "picture {n}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    o.stdout
}

fn px(rgb: &[u8], x: u32, y: u32) -> [i32; 3] {
    let i = ((y * W + x) * 3) as usize;
    [
        i32::from(rgb[i]),
        i32::from(rgb[i + 1]),
        i32::from(rgb[i + 2]),
    ]
}

#[track_caller]
fn near(got: [i32; 3], want: [i32; 3], tol: i32) {
    for k in 0..3 {
        assert!(
            (got[k] - want[k]).abs() <= tol,
            "got {got:?}, want {want:?} (within {tol})"
        );
    }
}

const RED: [u8; 3] = [200, 40, 40];
const GREEN: [u8; 3] = [40, 200, 40];
const BLUE: [u8; 3] = [40, 40, 200];

fn c(rgb: [u8; 3]) -> [i32; 3] {
    rgb.map(i32::from)
}

#[test]
fn a_trimmed_clip_has_the_trimmed_length_and_starts_where_it_was_cut() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("er-trim");
    r.clip("src.mp4", &[(RED, 1.0), (GREEN, 1.0), (BLUE, 1.0)], true);
    let out = r.render(json!({
        "tracks": [{"clips": [{"path": "src.mp4", "trim_start": 1.2, "trim_end": 2.6}]}],
        "output": "trim.mp4"
    }));
    assert_eq!(out["expected_frames"], json!(14));
    let f = r.path("trim.mp4");
    assert_eq!(count_frames(&f), 14);
    let vd = stream_duration(&f, "v").unwrap();
    assert!((vd - 1.4).abs() < 0.051, "video {vd}");
    let ad = stream_duration(&f, "a").unwrap();
    assert!((ad - 1.4).abs() < 0.05, "sound {ad}");
    // 1.2 s of the source is green, 2.0 s on blue: pictures 0..7 green, 8.. blue
    near(px(&frame(&f, 0), 32, 24), c(GREEN), 6);
    near(px(&frame(&f, 7), 32, 24), c(GREEN), 6);
    near(px(&frame(&f, 8), 32, 24), c(BLUE), 6);
    near(px(&frame(&f, 13), 32, 24), c(BLUE), 6);
}

#[test]
fn a_crossfade_is_the_mean_of_the_two_clips_halfway() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("er-xfade");
    r.clip("a.mp4", &[(RED, 2.0)], true);
    r.clip("b.mp4", &[(BLUE, 2.0)], true);
    r.render(json!({
        "tracks": [{"clips": [
            {"path": "a.mp4"},
            {"path": "b.mp4", "transition": {"kind": "crossfade", "duration": 1.0}}
        ]}],
        "output": "xf.mp4"
    }));
    let f = r.path("xf.mp4");
    // 20 + 20 pictures, 10 of them shared
    assert_eq!(count_frames(&f), 30);
    let ad = stream_duration(&f, "a").unwrap();
    assert!((ad - 3.0).abs() < 0.05, "sound {ad}");
    near(px(&frame(&f, 5), 32, 24), c(RED), 6);
    // the blend starts at picture 10; picture 15 is halfway
    let mid = px(&frame(&f, 15), 32, 24);
    let mean = [
        (i32::from(RED[0]) + i32::from(BLUE[0])) / 2,
        (i32::from(RED[1]) + i32::from(BLUE[1])) / 2,
        (i32::from(RED[2]) + i32::from(BLUE[2])) / 2,
    ];
    near(mid, mean, 8);
    near(px(&frame(&f, 25), 32, 24), c(BLUE), 6);
}

#[test]
fn a_fade_through_black_is_dark_halfway_and_a_cut_is_not() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("er-black");
    r.clip("a.mp4", &[(RED, 2.0)], false);
    r.clip("b.mp4", &[(GREEN, 2.0)], false);
    r.render(json!({
        "tracks": [{"clips": [
            {"path": "a.mp4"},
            {"path": "b.mp4", "transition": {"kind": "fade_black", "duration": 1.0}}
        ]}],
        "output": "fb.mp4"
    }));
    let f = r.path("fb.mp4");
    assert_eq!(count_frames(&f), 30);
    // no sound in the sources: none in the film
    assert_eq!(stream_duration(&f, "a"), None);
    // the blend runs over pictures 10 to 19 with P = 1 - k/10: the first clip at 2P - 1
    // of its colour until halfway, black at picture 15, the second at 1 - 2P after it
    let scaled = |rgb: [u8; 3], f: f64| rgb.map(|v| (f64::from(v) * f).round() as i32);
    near(px(&frame(&f, 12), 32, 24), scaled(RED, 0.6), 6);
    near(px(&frame(&f, 15), 32, 24), [0, 0, 0], 4);
    near(px(&frame(&f, 18), 32, 24), scaled(GREEN, 0.6), 6);
    near(px(&frame(&f, 29), 32, 24), c(GREEN), 6);
    // a cut: 40 pictures, red then green with nothing between
    r.render(json!({
        "tracks": [{"clips": [{"path": "a.mp4"}, {"path": "b.mp4"}]}],
        "output": "cut.mp4"
    }));
    let f = r.path("cut.mp4");
    assert_eq!(count_frames(&f), 40);
    near(px(&frame(&f, 19), 32, 24), c(RED), 6);
    near(px(&frame(&f, 20), 32, 24), c(GREEN), 6);
}

#[test]
fn an_upper_track_and_a_logo_are_where_they_were_put() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("er-layers");
    r.clip("main.mp4", &[(BLUE, 2.0)], true);
    r.clip("pip.mp4", &[(RED, 1.0)], false);
    std::fs::write(r.path("logo.png"), png(16, 16, [40, 200, 40])).unwrap();
    std::fs::write(r.path("mark.png"), png(16, 16, [255, 255, 255])).unwrap();
    r.render(json!({
        "tracks": [
            {"clips": [{"path": "main.mp4"}]},
            {"clips": [{"path": "pip.mp4", "start": 0.5}],
             "layout": {"anchor": "top_left", "scale": 0.5}}
        ],
        "overlays": [
            {"kind": "logo", "path": "logo.png", "anchor": "bottom_right", "margin": 0, "scale": 0.25},
            {"kind": "watermark", "path": "mark.png", "anchor": "top_right", "margin": 0, "scale": 0.25, "opacity": 0.5}
        ],
        "output": "layers.mp4"
    }));
    let f = r.path("layers.mp4");
    assert_eq!(count_frames(&f), 20);
    // the picture in picture: 32 x 24 at the top left from 0.5 s to 1.5 s
    let before = frame(&f, 2);
    let during = frame(&f, 10);
    let after = frame(&f, 17);
    near(px(&before, 8, 6), c(BLUE), 6);
    near(px(&during, 8, 6), c(RED), 6);
    near(px(&during, 44, 16), c(BLUE), 6);
    near(px(&after, 8, 6), c(BLUE), 6);
    // the logo: 16 x 16 in the bottom right corner, the whole film
    for p in [&before, &during, &after] {
        near(px(p, 56, 40), c(GREEN), 6);
        near(px(p, 40, 40), c(BLUE), 6);
        // the watermark: white at half over blue, top right
        near(px(p, 56, 8), [148, 148, 228], 8);
    }
}

#[test]
fn colour_correction_follows_the_formulas() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("er-color");
    let grey = [100u8, 100, 100];
    r.clip("g.mp4", &[(grey, 1.0)], false);
    r.clip("red.mp4", &[(RED, 1.0)], false);
    r.render(json!({
        "tracks": [{"clips": [
            {"path": "red.mp4", "color": {"saturation": 0}},
            {"path": "g.mp4", "color": {"brightness": 0.1}},
            {"path": "g.mp4", "color": {"contrast": 2}}
        ]}],
        "output": "col.mp4"
    }));
    let f = r.path("col.mp4");
    assert_eq!(count_frames(&f), 30);
    // saturation 0: grey of the red's lightness (BT.601: 0.299 R + 0.587 G + 0.114 B)
    let y = (0.299 * 200.0 + 0.587 * 40.0 + 0.114 * 40.0_f64).round() as i32;
    near(px(&frame(&f, 5), 32, 24), [y, y, y], 6);
    // on the studio-range lightness Y = 16 + 219/255 v: brightness b adds 255 b to Y,
    // contrast k gives (Y - 128) k + 128; back to v = (Y - 16) 255/219
    let to_y = |v: f64| 16.0 + 219.0 / 255.0 * v;
    let to_v = |y: f64| ((y - 16.0) * 255.0 / 219.0).round() as i32;
    let b = to_v(to_y(100.0) + 255.0 * 0.1);
    near(px(&frame(&f, 15), 32, 24), [b, b, b], 6);
    let k = to_v((to_y(100.0) - 128.0) * 2.0 + 128.0);
    near(px(&frame(&f, 25), 32, 24), [k, k, k], 6);
}

#[test]
fn text_band_subtitles_and_text_watermark_show_in_their_time() {
    if !have_ffmpeg() || sf_video::overlay::default_font().is_none() {
        eprintln!("NOTE: no font file found, so the text test is skipped.");
        return;
    }
    let mut r = rig("er-text");
    r.clip("k.mp4", &[([0, 0, 0], 2.0)], false);
    r.render(json!({
        "tracks": [{"clips": [{"path": "k.mp4"}]}],
        "overlays": [
            {"kind": "text_band", "text": "Part 1: it's [new], 100%", "position": "top", "height": 0.25,
             "band_color": "#ffffff", "band_opacity": 1.0, "text_color": "#000000", "end": 1.0},
            {"kind": "subtitles", "lines": [{"start": 1.2, "end": 1.6, "text": "HELLO; ok"}],
             "font_size": 14, "box_opacity": 0},
            {"kind": "watermark", "text": "W", "anchor": "bottom_left", "margin": 0, "font_size": 12, "opacity": 1.0}
        ],
        "output": "text.mp4"
    }));
    let f = r.path("text.mp4");
    assert_eq!(count_frames(&f), 20);
    // the band: 12 rows of white at the top until 1 s (its corner holds no text)
    near(px(&frame(&f, 3), 1, 1), [255, 255, 255], 8);
    near(px(&frame(&f, 3), 1, 20), [0, 0, 0], 8);
    near(px(&frame(&f, 14), 1, 1), [0, 0, 0], 8);
    // the band holds black text: some dark pixels in the band's middle row
    let band = frame(&f, 3);
    assert!(
        (8..56).any(|x| px(&band, x, 6)[0] < 128),
        "no text in the band"
    );
    // subtitles: bright pixels in the lower middle only from 1.2 s to 1.6 s
    let bright = |p: &[u8]| -> usize {
        let mut n = 0;
        for y in 20..44 {
            for x in 16..W {
                if px(p, x, y)[0] > 128 {
                    n += 1;
                }
            }
        }
        n
    };
    assert_eq!(bright(&frame(&f, 10)), 0);
    assert!(bright(&frame(&f, 14)) > 10, "no subtitle at 1.4 s");
    assert_eq!(bright(&frame(&f, 17)), 0);
    // the watermark letter in the bottom left corner, all the time
    let corner = |p: &[u8]| {
        (0..12)
            .flat_map(|x| (36..48).map(move |y| (x, y)))
            .filter(|&(x, y)| px(p, x, y)[0] > 128)
            .count()
    };
    assert!(corner(&frame(&f, 0)) > 3 && corner(&frame(&f, 19)) > 3);
}

#[test]
fn a_split_clip_renders_to_the_same_film_and_a_muted_track_has_no_sound() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("er-split");
    r.clip("s.mp4", &[(RED, 1.0), (GREEN, 1.0)], true);
    let tracks = json!([{"clips": [{"path": "s.mp4"}]}]);
    let sp = r.ok(
        "video.edit_split",
        json!({"tracks": tracks, "fps": 10, "at": 1.3}),
    );
    assert_eq!(
        (sp["first"].clone(), sp["second"].clone()),
        (json!(0), json!(1))
    );
    let clips = sp["tracks"][0]["clips"].as_array().unwrap().clone();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0]["trim_end"], json!(1.3));
    assert_eq!(clips[1]["trim_start"], json!(1.3));
    assert_eq!(clips[1]["path"], json!("s.mp4"));
    // the halves joined again: the same 20 pictures, green from picture 10
    let mut t = sp["tracks"].clone();
    t[0]["mute"] = json!(true);
    r.render(json!({"tracks": t, "output": "split.mp4"}));
    let f = r.path("split.mp4");
    assert_eq!(count_frames(&f), 20);
    near(px(&frame(&f, 9), 32, 24), c(RED), 6);
    near(px(&frame(&f, 10), 32, 24), c(GREEN), 6);
    near(px(&frame(&f, 13), 32, 24), c(GREEN), 6);
    assert_eq!(stream_duration(&f, "a"), None);
    // the plan says the same without running
    let p = r.ok(
        "video.edit_plan",
        json!({"tracks": sp["tracks"], "fps": 10, "output": "p.mp4"}),
    );
    assert_eq!(p["frames"], json!(20));
    assert_eq!(p["timeline"]["clips"][1]["start"], json!(1.3));
    assert_eq!(p["has_audio"], json!(true));
}

#[test]
fn a_picture_folder_film_gets_a_logo_and_colour() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("er-frames");
    let fr = r.path("frames");
    std::fs::create_dir_all(&fr).unwrap();
    for k in 1..=6 {
        std::fs::write(fr.join(format!("frame_{k:04}.png")), png(W, H, RED)).unwrap();
    }
    std::fs::write(r.path("logo.png"), png(16, 16, [40, 40, 200])).unwrap();
    r.ok(
        "video.encode",
        json!({"frames_dir": "frames", "output": "f.mp4", "fps": 10, "crf": 0,
               "color": {"saturation": 0},
               "overlays": [{"kind": "logo", "path": "logo.png", "anchor": "top_left", "margin": 0, "scale": 0.25}]}),
    );
    let f = r.path("f.mp4");
    assert_eq!(count_frames(&f), 6);
    let y = (0.299 * 200.0 + 0.587 * 40.0 + 0.114 * 40.0_f64).round() as i32;
    let p = frame(&f, 3);
    // the logo is drawn after the colour, so it keeps its own colour
    near(px(&p, 8, 8), c(BLUE), 6);
    near(px(&p, 40, 30), [y, y, y], 6);
}

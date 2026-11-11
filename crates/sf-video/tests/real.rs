#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The export with the REAL ffmpeg and ffprobe, on clips of at most 64 x 48 pixels and 20
//! pictures. A test is skipped (with a note on the screen) when ffmpeg is not installed, and the
//! hardware encoders are skipped when the try in `video.encoders` says they do not work here.

mod common;

use common::{real_frames, scratch};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_video::commands::register;
use sf_video::detect::{detect_cached, parse_codec_list};
use sf_video::plan::{Codec, png_size};
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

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

fn rig(label: &str, n: u32, w: u32, h: u32) -> Rig {
    let dir = scratch(label);
    real_frames(&dir, n, w, h);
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
        v
    }
    fn probe(&mut self, file: &str) -> Value {
        self.ok("video.probe", json!({"path": file, "count_frames": true}))["result"].clone()
    }
    fn stream(&mut self, file: &str, kind: &str) -> Option<Value> {
        self.probe(file)["streams"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["type"] == kind)
            .cloned()
    }
    /// A film of the pictures, 10 a second.
    fn film(&mut self, out: &str, extra: Value) -> Value {
        let mut a = json!({"frames_dir": "frames", "output": out, "fps": 10});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        self.ok("video.encode", a)
    }
}

/// Check the first video stream of a file: codec, size, number of pictures and the length.
fn check_video(r: &mut Rig, file: &str, codec: &str, w: u64, h: u64, frames: u64, seconds: f64) {
    let p = r.probe(file);
    let v = r.stream(file, "video").expect("a video stream");
    assert_eq!(v["codec"], codec, "{file}: {p}");
    assert_eq!(
        (v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap()),
        (w, h),
        "{file}"
    );
    assert_eq!(v["frames"].as_f64().unwrap() as u64, frames, "{file}: {p}");
    let d = p["duration"].as_f64().unwrap();
    // within one picture of the length frames / fps
    assert!(
        (d - seconds).abs() <= seconds / frames as f64 + 1e-9,
        "{file}: {d} s, wanted {seconds}"
    );
}

#[test]
fn ten_pictures_become_an_mp4_with_h264() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("real-mp4", 10, 64, 48);
    let v = r.film("out.mp4", json!({"codec": "h264", "crf": 18}));
    assert_eq!(v["result"]["encoder"], "libx264");
    assert_eq!(v["result"]["frames_encoded"], 10);
    assert!(v["result"]["bytes"].as_u64().unwrap() > 100);
    check_video(&mut r, "out.mp4", "h264", 64, 48, 10, 1.0);
    let s = r.stream("out.mp4", "video").unwrap();
    assert_eq!(s["pix_fmt"], "yuv420p");
    assert_eq!(s["fps"], 10.0);
    // the same with a bitrate
    r.film(
        "rate.mp4",
        json!({"bitrate_kbps": 200, "preset": "ultrafast"}),
    );
    check_video(&mut r, "rate.mp4", "h264", 64, 48, 10, 1.0);
}

#[test]
fn webm_with_vp9_gif_and_mkv_with_av1() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("real-others", 10, 64, 48);
    r.film("out.webm", json!({}));
    check_video(&mut r, "out.webm", "vp9", 64, 48, 10, 1.0);
    r.film("out.gif", json!({}));
    check_video(&mut r, "out.gif", "gif", 64, 48, 10, 1.0);
    // the palette method: a gif has up to 256 colours; the 10 frames change colour, so they differ
    // AV1 in mkv: the SVT encoder, or the libaom one when that does not take this clip
    let first = r.call(
        "video.encode",
        json!({"frames_dir": "frames", "output": "out.mkv", "fps": 10, "codec": "av1"}),
    );
    let used = if first["ok"] == json!(true) {
        "libsvtav1"
    } else {
        eprintln!(
            "NOTE: libsvtav1 did not take the clip ({}); libaom-av1 is used.",
            first["error"]["message"]
        );
        r.ok(
            "video.encode",
            json!({"frames_dir": "frames", "output": "out.mkv", "fps": 10, "codec": "av1_aom", "preset": "8"}),
        );
        "libaom-av1"
    };
    eprintln!("NOTE: the av1 clip was made with {used}");
    check_video(&mut r, "out.mkv", "av1", 64, 48, 10, 1.0);
}

#[test]
fn scaling_padding_rounding_and_frame_rate_conversion() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("real-size", 10, 64, 48);
    // scaled up with the lanczos filter
    r.film("big.mp4", json!({"width": 128, "height": 96}));
    check_video(&mut r, "big.mp4", "h264", 128, 96, 10, 1.0);
    // only a width keeps the shape
    r.film("w.mp4", json!({"width": 32}));
    check_video(&mut r, "w.mp4", "h264", 32, 24, 10, 1.0);
    // padded into a square
    r.film("pad.mp4", json!({"width": 64, "height": 64, "pad": true}));
    check_video(&mut r, "pad.mp4", "h264", 64, 64, 10, 1.0);
    // twice the rate: twice the pictures, the same length
    r.film("fps20.mp4", json!({"output_fps": 20}));
    check_video(&mut r, "fps20.mp4", "h264", 64, 48, 20, 1.0);
    // an odd size is refused, or rounded up with a warning
    let e = r.call(
        "video.encode",
        json!({"frames_dir": "frames", "output": "odd.mp4", "width": 63, "height": 47}),
    );
    assert_eq!(e["ok"], false);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("The width 63 is odd")
    );
    assert!(!r.dir.join("odd.mp4").exists());
    let v = r.film(
        "odd2.mp4",
        json!({"width": 63, "height": 47, "round_size": true}),
    );
    assert!(v["warnings"][0].as_str().unwrap().contains("rounded up"));
    check_video(&mut r, "odd2.mp4", "h264", 64, 48, 10, 1.0);
    // pictures that are odd themselves
    let mut o = rig("real-odd", 6, 63, 47);
    o.film("o.mp4", json!({"round_size": true}));
    check_video(&mut o, "o.mp4", "h264", 64, 48, 6, 0.6);
    // a range of the pictures
    r.film("part.mp4", json!({"start_number": 3, "frame_count": 4}));
    check_video(&mut r, "part.mp4", "h264", 64, 48, 4, 0.4);
    // 10 of 20 pictures at 30 a second: exactly 10 come out, not 11
    let mut s = rig("real-count", 20, 64, 48);
    s.film("c30.mp4", json!({"fps": 30, "frame_count": 10}));
    check_video(&mut s, "c30.mp4", "h264", 64, 48, 10, 1.0 / 3.0);
}

#[test]
fn a_picture_sequence_and_copy() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("real-seq", 10, 64, 48);
    std::fs::create_dir_all(r.dir.join("out")).unwrap();
    let v = r.film("out/shot_%04d.png", json!({"width": 32, "height": 24}));
    assert_eq!(v["result"]["codec"], "png_sequence");
    assert_eq!(v["result"]["frames_encoded"], 10);
    for k in 1..=10 {
        let f = r.dir.join(format!("out/shot_{k:04}.png"));
        assert_eq!(png_size(&f), Some((32, 24)), "{}", f.display());
    }
    assert!(!r.dir.join("out/shot_0011.png").exists());
    let total: u64 = (1..=10)
        .map(|k| {
            std::fs::metadata(r.dir.join(format!("out/shot_{k:04}.png")))
                .unwrap()
                .len()
        })
        .sum();
    assert_eq!(v["result"]["bytes"], total);
    // copy: the pictures themselves in an mkv
    r.film("raw.mkv", json!({"codec": "copy"}));
    check_video(&mut r, "raw.mkv", "png", 64, 48, 10, 1.0);
}

#[test]
fn sound_is_mixed_in_with_an_offset_a_fade_and_the_length_of_the_film() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("real-audio", 20, 64, 48); // 2 seconds at 10 a second
    let make = |name: &str, freq: u32, secs: f64| {
        let p = r.dir.join(name);
        let st = Command::new(sf_video::ffmpeg_program())
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency={freq}:duration={secs}"))
            .arg(&p)
            .status()
            .unwrap();
        assert!(st.success());
        p
    };
    make("a440.wav", 440, 3.0); // longer than the film
    make("b880.flac", 880, 0.5); // shorter than the film
    let v = r.film(
        "sound.mp4",
        json!({"audio": [
            {"path": "a440.wav", "offset": 0.2, "fade_out": 0.5},
            {"path": "b880.flac", "offset": 1.0, "volume": 0.5}
        ]}),
    );
    assert_eq!(v["result"]["frames_encoded"], 20);
    let a = r.stream("sound.mp4", "audio").expect("an audio stream");
    assert_eq!(a["codec"], "aac");
    let video = r.stream("sound.mp4", "video").unwrap();
    let (da, dv) = (
        a["duration"].as_f64().unwrap(),
        video["duration"].as_f64().unwrap(),
    );
    assert!((da - dv).abs() <= 0.1, "audio {da} s, video {dv} s");
    assert!((r.probe("sound.mp4")["duration"].as_f64().unwrap() - 2.0).abs() <= 0.1);
    // listen: silence before the offset of 0.2 s, sound in the middle, and a fade at the end
    let loud = |from: f64, len: f64| -> f64 {
        let o = Command::new(sf_video::ffmpeg_program())
            .args([
                "-hide_banner",
                "-nostats",
                "-ss",
                &from.to_string(),
                "-t",
                &len.to_string(),
                "-i",
            ])
            .arg(r.dir.join("sound.mp4"))
            .args(["-vn", "-af", "volumedetect", "-f", "null", "-"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&o.stderr).into_owned();
        let at = text
            .find("max_volume: ")
            .unwrap_or_else(|| panic!("{text}"));
        text[at + 12..]
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let before = loud(0.0, 0.15);
    let middle = loud(0.5, 0.2);
    let end = loud(1.9, 0.1);
    assert!(before < -60.0, "silence before the offset: {before} dB");
    assert!(
        middle > -25.0 && middle < -10.0,
        "a sine (lavfi makes it 18 dB below full scale) in the middle: {middle} dB"
    );
    assert!(
        end < middle - 6.0,
        "the fade-out at the end: {end} dB against {middle} dB"
    );
    // from 1.0 s the short sound (half as loud) plays on top of the first: the peak is higher
    let both = loud(1.05, 0.2);
    assert!(
        both > middle + 1.0 && both < middle + 6.0,
        "{both} dB against {middle} dB"
    );
    // a webm gets opus
    r.film("sound.webm", json!({"audio": [{"path": "a440.wav"}]}));
    let a = r
        .stream("sound.webm", "audio")
        .expect("an audio stream in the webm");
    assert_eq!(a["codec"], "opus");
}

#[test]
fn encoders_agree_with_ffmpeg_and_the_hardware_ones_are_tried() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("real-encoders", 2, 64, 48);
    let v = r.ok("video.encoders", json!({}))["result"].clone();
    let listed = Command::new(sf_video::ffmpeg_program())
        .args(["-hide_banner", "-encoders"])
        .output()
        .unwrap();
    let names = parse_codec_list(&String::from_utf8_lossy(&listed.stdout));
    for e in v["encoders"].as_array().unwrap() {
        let enc = e["encoder"].as_str().unwrap();
        let want = enc == "copy" || names.contains(enc);
        assert_eq!(e["present"], want, "{enc}");
        if e["hardware"] == true && want {
            assert!(
                e["hardware_ok"].is_boolean(),
                "{enc}: a present hardware encoder is tried"
            );
        } else {
            assert!(e["hardware_ok"].is_null(), "{enc}");
        }
        eprintln!(
            "NOTE: {} present={} hardware_ok={}",
            e["codec"], e["present"], e["hardware_ok"]
        );
    }
    assert!(v["containers"]["mp4"].is_boolean());
}

fn hardware_test(label: &str, codec: Codec, probe_codec: &str) {
    if !have_ffmpeg() {
        return;
    }
    let caps = detect_cached(&sf_video::ffmpeg_program(), false).unwrap();
    if !caps.usable(codec) {
        eprintln!(
            "NOTE: {} does not work on this machine (the try said: {:?}), so this test is skipped.",
            codec.name(),
            caps.encoder(codec).and_then(|e| e.note.clone())
        );
        return;
    }
    let mut r = rig(label, 10, 64, 48);
    // hardware encoders have a smallest picture, so the clip is scaled up on the way
    let v = r.film(
        "hw.mkv",
        json!({"codec": codec.name(), "width": 256, "height": 144, "fallback": false}),
    );
    assert_eq!(v["result"]["encoder"], codec.encoder());
    assert_eq!(v["result"]["used_fallback"], false);
    check_video(&mut r, "hw.mkv", probe_codec, 256, 144, 10, 1.0);
    eprintln!("NOTE: {} worked on this machine", codec.name());
}

#[test]
fn h264_nvenc_when_it_works_here() {
    hardware_test("real-h264-nvenc", Codec::H264Nvenc, "h264");
}

#[test]
fn av1_nvenc_when_it_works_here() {
    hardware_test("real-av1-nvenc", Codec::Av1Nvenc, "av1");
}

#[test]
fn hevc_nvenc_when_it_works_here() {
    hardware_test("real-hevc-nvenc", Codec::HevcNvenc, "hevc");
}

#[test]
fn a_hardware_encoder_that_cannot_start_falls_back_to_software() {
    if !have_ffmpeg() {
        return;
    }
    let caps = detect_cached(&sf_video::ffmpeg_program(), false).unwrap();
    // av1_vaapi is present in this ffmpeg but needs a device the machine may not have
    if !caps
        .encoder(Codec::Av1Vaapi)
        .is_some_and(|e| e.present && e.hardware_ok == Some(false))
    {
        eprintln!(
            "NOTE: no hardware encoder here is present and failing, so the real fallback is skipped."
        );
        return;
    }
    let mut r = rig("real-fallback", 10, 64, 48);
    let v = r.film(
        "fb.mkv",
        json!({"codec": "av1_vaapi", "width": 256, "height": 144}),
    );
    assert_eq!(v["result"]["used_fallback"], true);
    assert!(
        v["warnings"][0]
            .as_str()
            .unwrap()
            .contains("av1_vaapi did not work here")
    );
    check_video(&mut r, "fb.mkv", "av1", 256, 144, 10, 1.0);
}

#[test]
fn png_size_reads_what_the_encoder_wrote() {
    let dir = scratch("real-pngsize");
    let f = real_frames(&dir, 1, 17, 9);
    assert_eq!(png_size(&f.join("frame_0001.png")), Some((17, 9)));
    assert_eq!(png_size(&f.join("nothing.png")), None);
    std::fs::write(f.join("junk.png"), b"not a picture at all, really not").unwrap();
    assert_eq!(png_size(&f.join("junk.png")), None);
}

#[test]
fn a_progress_file_of_a_real_film_of_11_pictures_ends_at_100_percent_done() {
    if !have_ffmpeg() {
        return;
    }
    let mut r = rig("real-progress", 11, 64, 48);
    let v = r.film(
        "out.mp4",
        json!({"codec": "h264", "crf": 23, "progress_file": "progress.json"}),
    );
    assert_eq!(v["result"]["frames_encoded"], 11);
    let text = std::fs::read_to_string(r.dir.join("progress.json")).unwrap();
    let p: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(p["state"], "done");
    assert_eq!(p["percent"], 100.0);
    assert_eq!(p["frame"], 11);
    // 11 pictures at 10 a second are 1.1 seconds long; the time written so far is the stamp of
    // the last packet written, which can lag the end by a few pictures (the encoder delays the
    // stamps of its B pictures): never more than 1.1, and well past the half
    let t = p["out_time_s"].as_f64().unwrap();
    assert!((0.5..=1.1).contains(&t), "{p}");
    assert!(text.ends_with("}\n"), "one line");
    assert!(!r.dir.join("progress.json.tmp").exists());
}

#[test]
fn a_real_ffmpeg_stops_when_the_cancel_file_appears_and_leaves_no_film() {
    if !have_ffmpeg() {
        return;
    }
    // 300 pictures of 64 x 48 into a film of 3840 x 2160 with the slowest preset: long enough
    let mut r = rig("real-cancel", 300, 64, 48);
    let cancel = r.dir.join("stop.flag");
    let c = cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        std::fs::write(&c, b"x").unwrap();
        std::time::Instant::now()
    });
    let e = r.call(
        "video.encode",
        json!({"frames_dir": "frames", "output": "out.mp4", "fps": 10, "codec": "h264",
               "preset": "veryslow", "width": 3840, "height": 2160, "cancel_file": "stop.flag",
               "progress_file": "progress.json"}),
    );
    let back = std::time::Instant::now();
    let asked = t.join().unwrap();
    assert_eq!(e["ok"], json!(false), "{e}");
    assert_eq!(e["error"]["code"], "cancelled", "{e}");
    assert!(
        back - asked < std::time::Duration::from_secs(5),
        "{:?}",
        back - asked
    );
    assert!(!r.dir.join("out.mp4").exists());
    assert!(!cancel.exists());
    let p: Value =
        serde_json::from_str(&std::fs::read_to_string(r.dir.join("progress.json")).unwrap())
            .unwrap();
    assert_eq!(p["state"], "cancelled");
}

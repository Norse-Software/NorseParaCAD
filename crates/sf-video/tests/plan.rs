#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The plan: exact argument lists, the checks, the sound graph. No ffmpeg is needed.

mod common;

use common::{empty_frames, png, scratch, strs};
use sf_video::plan::{AudioInput, Codec, Options, Plan, audio_filter, split_pattern};
use std::path::Path;

/// The first arguments every plan starts with when nothing may be replaced.
const HEAD: [&str; 7] = [
    "-progress",
    "pipe:1",
    "-nostats",
    "-hide_banner",
    "-loglevel",
    "error",
    "-n",
];

struct Rig {
    dir: std::path::PathBuf,
    frames: std::path::PathBuf,
}

fn rig(label: &str, n: u32) -> Rig {
    let dir = scratch(label);
    let frames = empty_frames(&dir, n);
    Rig { dir, frames }
}

impl Rig {
    fn opts(&self, out: &str) -> Options {
        Options::new(&self.frames, self.dir.join(out))
    }
    fn input(&self) -> String {
        self.frames.join("frame_%04d.png").display().to_string()
    }
    /// The expected arguments: the head, the input, then the given tail and the output.
    fn expect(&self, fps: &str, tail: &[&str], out: &str) -> Vec<String> {
        let mut v = strs(&HEAD);
        v.extend(strs(&["-framerate", fps, "-start_number", "1", "-i"]));
        v.push(self.input());
        v.extend(strs(tail));
        v.push(self.dir.join(out).display().to_string());
        v
    }
}

fn err(o: &Options) -> String {
    Plan::new(o).unwrap_err().message
}

#[test]
fn h264_in_mp4_has_the_exact_arguments() {
    let r = rig("h264", 10);
    let p = Plan::new(&r.opts("out.mp4")).unwrap();
    assert_eq!(
        p.args,
        r.expect(
            "30",
            &[
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "20",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart"
            ],
            "out.mp4"
        )
    );
    assert_eq!(p.frames, 10);
    assert_eq!(p.expected_frames, 10);
    assert!((p.duration - 10.0 / 30.0).abs() < 1e-12);
    assert_eq!(p.encoder, "libx264");
}

#[test]
fn overwrite_gives_dash_y_and_nothing_else_does() {
    let r = rig("overwrite", 3);
    let mut o = r.opts("out.mp4");
    o.overwrite = true;
    let p = Plan::new(&o).unwrap();
    assert_eq!(p.args[6], "-y");
    assert!(!p.args.contains(&"-n".to_owned()));
    let q = Plan::new(&r.opts("out.mp4")).unwrap();
    assert_eq!(q.args[6], "-n");
    assert!(!q.args.contains(&"-y".to_owned()));
}

#[test]
fn nvenc_encoders_use_cq_and_p_presets() {
    let r = rig("nvenc", 4);
    let mut o = r.opts("out.mp4");
    o.codec = Some(Codec::H264Nvenc);
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect(
            "30",
            &[
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p5",
                "-rc",
                "vbr",
                "-cq",
                "23",
                "-b:v",
                "0",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart"
            ],
            "out.mp4"
        )
    );
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::HevcNvenc);
    o.bitrate_kbps = Some(8000);
    o.preset = Some("p7".into());
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect(
            "30",
            &[
                "-c:v",
                "hevc_nvenc",
                "-preset",
                "p7",
                "-rc",
                "vbr",
                "-b:v",
                "8000k",
                "-pix_fmt",
                "yuv420p"
            ],
            "out.mkv"
        )
    );
    let mut o = r.opts("out.webm");
    o.codec = Some(Codec::Av1Nvenc);
    o.crf = Some(100);
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect(
            "30",
            &[
                "-c:v",
                "av1_nvenc",
                "-preset",
                "p5",
                "-rc",
                "vbr",
                "-cq",
                "100",
                "-b:v",
                "0",
                "-pix_fmt",
                "yuv420p"
            ],
            "out.webm"
        )
    );
}

#[test]
fn hevc_in_mp4_is_tagged_for_players() {
    let r = rig("hevc", 4);
    let mut o = r.opts("out.mp4");
    o.codec = Some(Codec::Hevc);
    o.crf = Some(28);
    o.preset = Some("slow".into());
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect(
            "30",
            &[
                "-c:v",
                "libx265",
                "-preset",
                "slow",
                "-crf",
                "28",
                "-pix_fmt",
                "yuv420p",
                "-tag:v",
                "hvc1",
                "-movflags",
                "+faststart"
            ],
            "out.mp4"
        )
    );
    // mov takes the tag too
    let mut o = r.opts("out.mov");
    o.codec = Some(Codec::Hevc);
    assert!(
        Plan::new(&o)
            .unwrap()
            .args
            .join(" ")
            .contains("-tag:v hvc1 -movflags +faststart")
    );
    // not in mkv: no tag there
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::Hevc);
    assert!(!Plan::new(&o).unwrap().args.contains(&"hvc1".to_owned()));
}

#[test]
fn av1_encoders_and_vp9_have_their_own_quality_flags() {
    let r = rig("av1", 4);
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::Av1);
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect(
            "30",
            &[
                "-c:v",
                "libsvtav1",
                "-preset",
                "8",
                "-crf",
                "30",
                "-pix_fmt",
                "yuv420p"
            ],
            "out.mkv"
        )
    );
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::Av1Aom);
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect(
            "30",
            &[
                "-c:v",
                "libaom-av1",
                "-cpu-used",
                "8",
                "-b:v",
                "0",
                "-crf",
                "30",
                "-pix_fmt",
                "yuv420p"
            ],
            "out.mkv"
        )
    );
    // webm picks vp9 by itself
    assert_eq!(
        Plan::new(&r.opts("out.webm")).unwrap().args,
        r.expect(
            "30",
            &[
                "-c:v",
                "libvpx-vp9",
                "-deadline",
                "good",
                "-cpu-used",
                "2",
                "-b:v",
                "0",
                "-crf",
                "31",
                "-pix_fmt",
                "yuv420p"
            ],
            "out.webm"
        )
    );
    // vp9 with a bitrate drops the crf
    let mut o = r.opts("out.mp4");
    o.codec = Some(Codec::Vp9);
    o.bitrate_kbps = Some(2500);
    let a = Plan::new(&o).unwrap().args;
    assert!(
        a.join(" ")
            .contains("-deadline good -cpu-used 2 -b:v 2500k -pix_fmt")
    );
    assert!(!a.contains(&"-crf".to_owned()));
}

#[test]
fn vaapi_uploads_the_pictures_and_has_no_pixel_format() {
    let r = rig("vaapi", 4);
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::Av1Vaapi);
    let mut want = strs(&HEAD);
    want.extend(strs(&[
        "-vaapi_device",
        "/dev/dri/renderD128",
        "-framerate",
        "30",
        "-start_number",
        "1",
        "-i",
    ]));
    want.push(r.input());
    want.extend(strs(&[
        "-c:v",
        "av1_vaapi",
        "-qp",
        "30",
        "-vf",
        "format=nv12,hwupload",
    ]));
    want.push(r.dir.join("out.mkv").display().to_string());
    assert_eq!(Plan::new(&o).unwrap().args, want);
}

#[test]
fn gif_uses_a_palette_and_loops_forever() {
    let r = rig("gif", 10);
    let mut o = r.opts("out.gif");
    o.fps = 10.0;
    o.output_fps = Some(5.0);
    o.width = Some(32);
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect(
            "10",
            &[
                "-c:v",
                "gif",
                "-vf",
                "fps=5,scale=32:-2:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5",
                "-loop",
                "0"
            ],
            "out.gif"
        )
    );
    // a gif of odd size is fine
    let mut o = r.opts("odd.gif");
    o.width = Some(33);
    o.height = Some(21);
    assert!(Plan::new(&o).is_ok());
}

#[test]
fn png_sequence_and_copy() {
    let r = rig("seq", 5);
    let mut o = r.opts("shot_%04d.png");
    o.codec = Some(Codec::PngSequence);
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect("30", &["-c:v", "png"], "shot_%04d.png")
    );
    // the codec follows from the ending when it is left out
    o.codec = None;
    assert_eq!(Plan::new(&o).unwrap().codec, Codec::PngSequence);
    // the first picture of the sequence is what must not be there
    std::fs::write(r.dir.join("shot_0001.png"), b"x").unwrap();
    assert!(err(&o).contains("shot_0001.png already exists"));
    o.overwrite = true;
    assert!(Plan::new(&o).is_ok());
    // copy keeps the pictures
    let mut o = r.opts("raw.mkv");
    o.codec = Some(Codec::Copy);
    assert_eq!(
        Plan::new(&o).unwrap().args,
        r.expect("30", &["-c:v", "copy"], "raw.mkv")
    );
    o.width = Some(64);
    assert!(err(&o).contains("no size or frame rate change"));
}

#[test]
fn size_and_frame_rate_make_a_filter_chain() {
    let r = rig("scale", 6);
    let mut o = r.opts("out.mp4");
    o.width = Some(640);
    o.height = Some(360);
    o.output_fps = Some(24.0);
    let a = Plan::new(&o).unwrap().args;
    let at = a.iter().position(|x| x == "-vf").unwrap();
    assert_eq!(a[at + 1], "fps=24,scale=640:360:flags=lanczos");
    // padding keeps the shape
    o.pad = true;
    o.output_fps = None;
    let a = Plan::new(&o).unwrap().args;
    let at = a.iter().position(|x| x == "-vf").unwrap();
    assert_eq!(
        a[at + 1],
        "scale=640:360:force_original_aspect_ratio=decrease:flags=lanczos,pad=640:360:(ow-iw)/2:(oh-ih)/2"
    );
    // only a height keeps the width in proportion
    let mut o = r.opts("out.mp4");
    o.height = Some(720);
    let a = Plan::new(&o).unwrap().args;
    let at = a.iter().position(|x| x == "-vf").unwrap();
    assert_eq!(a[at + 1], "scale=-2:720:flags=lanczos");
    // padding needs both
    let mut o = r.opts("out.mp4");
    o.pad = true;
    o.width = Some(640);
    assert!(err(&o).contains("`pad` needs both"));
}

#[test]
fn frame_rate_conversion_changes_the_picture_count_not_the_length() {
    let r = rig("fps", 30);
    let mut o = r.opts("out.mp4");
    o.fps = 30.0;
    o.output_fps = Some(60.0);
    let p = Plan::new(&o).unwrap();
    assert!((p.duration - 1.0).abs() < 1e-12);
    assert_eq!(p.frames, 30);
    assert_eq!(p.expected_frames, 60);
    // a rate that is not whole is written with its decimals
    o.fps = 29.97;
    o.output_fps = None;
    let a = Plan::new(&o).unwrap().args;
    let at = a.iter().position(|x| x == "-framerate").unwrap();
    assert_eq!(a[at + 1], "29.97");
}

#[test]
fn frame_count_limits_the_length_read() {
    let r = rig("count", 10);
    let mut o = r.opts("out.mp4");
    o.frame_count = Some(3);
    o.fps = 30.0;
    let p = Plan::new(&o).unwrap();
    assert_eq!(p.frames, 3);
    let at = p.args.iter().position(|x| x == "-t").unwrap();
    // 3/30 = 0.1 seconds, cut short a little rather than long
    assert_eq!(p.args[at + 1], "0.1");
    // 10/30 = 0.3333333...: written down to the millionth, and cut short (0.333333, not 0.333334)
    let mut o = r.opts("third.mp4");
    o.frame_count = Some(10);
    let p = Plan::new(&o).unwrap();
    let at = p.args.iter().position(|x| x == "-t").unwrap();
    assert_eq!(p.args[at + 1], "0.333333");
    assert!(p.args[at + 1..].contains(&"-i".to_owned()));
    // without frame_count there is no -t
    assert!(
        !Plan::new(&r.opts("b.mp4"))
            .unwrap()
            .args
            .contains(&"-t".to_owned())
    );
    // a start number other than 1
    let mut o = r.opts("c.mp4");
    o.start_number = 4;
    let p = Plan::new(&o).unwrap();
    assert_eq!(p.frames, 7);
    let at = p.args.iter().position(|x| x == "-start_number").unwrap();
    assert_eq!(p.args[at + 1], "4");
}

#[test]
fn odd_sizes_are_refused_or_rounded() {
    let r = rig("odd", 4);
    let mut o = r.opts("out.mp4");
    o.width = Some(63);
    o.height = Some(48);
    let m = err(&o);
    assert!(m.contains("The width 63 is odd"), "{m}");
    o.width = Some(64);
    o.height = Some(47);
    assert!(err(&o).contains("The height 47 is odd"));
    o.round_size = true;
    let p = Plan::new(&o).unwrap();
    assert_eq!(p.size, Some((64, 48)));
    assert!(p.warnings[0].contains("rounded up to 48"));
    let at = p.args.iter().position(|x| x == "-vf").unwrap();
    assert_eq!(p.args[at + 1], "scale=64:48:flags=lanczos");
    // codecs that do not convert to yuv420p take odd sizes
    // vp9 keeps any size
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::Vp9);
    o.width = Some(63);
    assert!(Plan::new(&o).is_ok());
    // h264 and av1 want even sizes too, whatever the hardware
    for c in [Codec::H264Nvenc, Codec::Hevc, Codec::Av1, Codec::Av1Vaapi] {
        let mut o = r.opts("out.mkv");
        o.codec = Some(c);
        o.width = Some(63);
        assert!(err(&o).contains("is odd"), "{c:?}");
    }
}

#[test]
fn odd_pictures_are_found_in_the_png_header() {
    let dir = scratch("oddsrc");
    let f = dir.join("frames");
    std::fs::create_dir_all(&f).unwrap();
    for k in 1..=2 {
        std::fs::write(f.join(format!("frame_{k:04}.png")), png(63, 47, [1, 2, 3])).unwrap();
    }
    let mut o = Options::new(&f, dir.join("out.mp4"));
    let m = err(&o);
    assert!(m.contains("The pictures are 63 x 47"), "{m}");
    o.round_size = true;
    let p = Plan::new(&o).unwrap();
    assert_eq!(p.size, Some((64, 48)));
    let at = p.args.iter().position(|x| x == "-vf").unwrap();
    assert_eq!(p.args[at + 1], "scale=64:48:flags=lanczos");
    // even pictures need no scaling
    for k in 1..=2 {
        std::fs::write(f.join(format!("frame_{k:04}.png")), png(64, 48, [1, 2, 3])).unwrap();
    }
    let p = Plan::new(&Options::new(&f, dir.join("o2.mp4"))).unwrap();
    assert!(!p.args.contains(&"-vf".to_owned()));
}

#[test]
fn containers_refuse_codecs_that_do_not_fit() {
    let r = rig("pairs", 3);
    let tries = [
        ("a.webm", Codec::H264, false),
        ("a.webm", Codec::Hevc, false),
        ("a.webm", Codec::Vp9, true),
        ("a.webm", Codec::Av1, true),
        ("a.mp4", Codec::Vp9, true),
        ("a.mp4", Codec::Av1, true),
        ("a.mp4", Codec::Copy, false),
        ("a.mp4", Codec::Gif, false),
        ("a.mov", Codec::H264, true),
        ("a.mov", Codec::Vp9, false),
        ("a.mov", Codec::Av1, false),
        ("a.mkv", Codec::Vp9, true),
        ("a.mkv", Codec::Copy, true),
        ("a.gif", Codec::H264, false),
        ("a.gif", Codec::Gif, true),
        ("a_%04d.png", Codec::H264, false),
    ];
    for (file, codec, fine) in tries {
        let mut o = r.opts(file);
        o.codec = Some(codec);
        let res = Plan::new(&o);
        assert_eq!(res.is_ok(), fine, "{file} {codec:?}: {res:?}");
        if !fine {
            let m = res.unwrap_err().message;
            assert!(m.contains("cannot go into a"), "{m}");
        }
    }
    let m = err(&{
        let mut o = r.opts("a.webm");
        o.codec = Some(Codec::H264);
        o
    });
    assert_eq!(m, "The codec h264 cannot go into a .webm file.");
    let m = err(&r.opts("a.avi"));
    assert!(m.contains("`.avi`"), "{m}");
}

#[test]
fn frames_must_be_there_and_the_first_missing_one_is_named() {
    let dir = scratch("gap");
    let f = empty_frames(&dir, 6);
    std::fs::remove_file(f.join("frame_0004.png")).unwrap();
    let o = Options::new(&f, dir.join("out.mp4"));
    let e = Plan::new(&o).unwrap_err();
    assert_eq!(e.code, "missing_frames");
    assert!(
        e.message.starts_with("Frame 4 is missing: frame_0004.png"),
        "{}",
        e.message
    );
    assert!(e.message.contains("Frame 5 and later"), "{}", e.message);
    // an exact count that goes past the end
    let f2 = empty_frames(&scratch("gap2"), 3);
    let mut o = Options::new(&f2, dir.join("out.mp4"));
    o.frame_count = Some(5);
    assert!(err(&o).starts_with("Frame 4 is missing"));
    o.frame_count = Some(3);
    assert!(Plan::new(&o).is_ok());
    // the last of the counted pictures is the one that is missing
    let f_two = empty_frames(&scratch("gap3"), 2);
    let mut o2 = Options::new(&f_two, dir.join("out.mp4"));
    o2.frame_count = Some(3);
    assert!(err(&o2).starts_with("Frame 3 is missing"));
    // nothing at the start number
    let mut o = Options::new(&f2, dir.join("out.mp4"));
    o.start_number = 2;
    assert_eq!(Plan::new(&o).unwrap().frames, 2);
    o.start_number = 9;
    assert!(err(&o).starts_with("Frame 9 is missing"));
    // a folder that is not there
    let o = Options::new(dir.join("nothing"), dir.join("out.mp4"));
    assert!(err(&o).contains("does not exist"));
    // a pattern of another shape
    let f3 = dir.join("f3");
    std::fs::create_dir_all(&f3).unwrap();
    for k in 0..4 {
        std::fs::write(f3.join(format!("img{k:03}.jpg")), b"").unwrap();
    }
    let mut o = Options::new(&f3, dir.join("out2.mp4"));
    o.pattern = "img%03d.jpg".into();
    o.start_number = 0;
    assert_eq!(Plan::new(&o).unwrap().frames, 4);
    o.pattern = "img.jpg".into();
    assert!(err(&o).contains("needs a number"));
    // frame_count 0
    let mut o = Options::new(&f2, dir.join("out3.mp4"));
    o.frame_count = Some(0);
    assert!(err(&o).contains("at least 1"));
}

#[test]
fn the_output_must_be_new_in_a_folder_that_exists() {
    let r = rig("outfile", 3);
    std::fs::write(r.dir.join("there.mp4"), b"x").unwrap();
    let mut o = r.opts("there.mp4");
    let e = Plan::new(&o).unwrap_err();
    assert_eq!(e.code, "file_exists");
    assert!(e.message.contains("there.mp4 already exists"));
    assert!(e.hint.unwrap().contains("overwrite"));
    o.overwrite = true;
    assert!(Plan::new(&o).is_ok());
    let o = Options::new(&r.frames, r.dir.join("no_such").join("out.mp4"));
    let e = Plan::new(&o).unwrap_err();
    assert_eq!(e.code, "output_folder_missing");
    assert!(e.message.contains("no_such"));
}

#[test]
fn numbers_are_checked_against_their_ranges() {
    let r = rig("ranges", 3);
    for bad in [0.0, 0.99, 240.5, f64::NAN, f64::INFINITY, -3.0] {
        let mut o = r.opts("out.mp4");
        o.fps = bad;
        assert!(err(&o).starts_with("fps must be from 1 to 240"), "{bad}");
        let mut o = r.opts("out.mp4");
        o.output_fps = Some(bad);
        assert!(
            err(&o).starts_with("output_fps must be from 1 to 240"),
            "{bad}"
        );
    }
    for ok in [1.0, 240.0] {
        let mut o = r.opts("out.mp4");
        o.fps = ok;
        assert!(Plan::new(&o).is_ok(), "{ok}");
    }
    // crf ranges follow the encoder
    let cases = [
        (Codec::H264, 51, 52),
        (Codec::Hevc, 51, 52),
        (Codec::H264Nvenc, 51, 52),
        (Codec::Av1, 63, 64),
        (Codec::Vp9, 63, 64),
        (Codec::Av1Nvenc, 255, 256),
    ];
    for (c, top, over) in cases {
        let mut o = r.opts("out.mkv");
        o.codec = Some(c);
        o.crf = Some(top);
        assert!(Plan::new(&o).is_ok(), "{c:?} {top}");
        o.crf = Some(0);
        assert!(Plan::new(&o).is_ok(), "{c:?} 0");
        o.crf = Some(over);
        let m = err(&o);
        assert!(
            m.contains(&format!("crf {over} is outside 0 to {top}")),
            "{m}"
        );
    }
    // bitrate
    let mut o = r.opts("out.mp4");
    o.bitrate_kbps = Some(49);
    assert!(err(&o).contains("outside 50 to 500000"));
    o.bitrate_kbps = Some(50);
    assert!(Plan::new(&o).is_ok());
    o.bitrate_kbps = Some(500_000);
    assert!(Plan::new(&o).is_ok());
    o.bitrate_kbps = Some(500_001);
    assert!(err(&o).contains("outside 50 to 500000"));
    o.bitrate_kbps = Some(5000);
    o.crf = Some(20);
    assert!(err(&o).contains("either `crf` or `bitrate_kbps`"));
    // presets
    let mut o = r.opts("out.mp4");
    o.preset = Some("p5".into());
    let m = err(&o);
    assert!(m.contains("`p5` is not one of ultrafast"), "{m}");
    o.preset = Some("veryslow".into());
    assert!(Plan::new(&o).is_ok());
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::Av1Vaapi);
    o.preset = Some("p5".into());
    assert!(err(&o).contains("takes no preset"));
    let mut o = r.opts("out.gif");
    o.crf = Some(3);
    assert!(err(&o).contains("takes no crf"));
    // sizes of zero
    let mut o = r.opts("out.gif");
    o.width = Some(0);
    assert!(err(&o).contains("width must be at least 1"));
}

fn audio_rig(label: &str, frames: u32) -> (Rig, std::path::PathBuf, std::path::PathBuf) {
    let r = rig(label, frames);
    let a = r.dir.join("a.wav");
    let b = r.dir.join("b.flac");
    std::fs::write(&a, b"x").unwrap();
    std::fs::write(&b, b"x").unwrap();
    (r, a, b)
}

#[test]
fn two_sounds_are_delayed_faded_mixed_and_cut_to_the_film() {
    // 50 pictures at 25 a second: the film is 2 seconds
    let (r, a, b) = audio_rig("audio2", 50);
    let mut o = r.opts("out.mp4");
    o.fps = 25.0;
    o.audio = vec![
        AudioInput {
            path: a.clone(),
            offset: 0.5,
            volume: 0.5,
            fade_in: 0.25,
            fade_out: 0.5,
        },
        AudioInput {
            path: b.clone(),
            offset: 0.0,
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 1.0,
        },
    ];
    let p = Plan::new(&o).unwrap();
    let length = 50.0 / 25.0;
    let delay_ms = (0.5f64 * 1000.0) as u32;
    let out_start = length - 0.5;
    let out_start_b = length - 1.0;
    let want = format!(
        "[1:a]adelay={delay_ms}:all=1,volume=0.5,afade=t=in:st=0.5:d=0.25,afade=t=out:st={out_start}:d=0.5[a1];\
         [2:a]afade=t=out:st={out_start_b}:d=1[a2];\
         [a1][a2]amix=inputs=2:duration=longest:normalize=0,apad=whole_dur=2,atrim=end=2[aout]"
    );
    assert_eq!(audio_filter(&o.audio, p.duration), want);
    assert_eq!(p.args, r.expect_audio(&a, &b, &want), "whole argument list");
}

impl Rig {
    fn expect_audio(&self, a: &Path, b: &Path, filter: &str) -> Vec<String> {
        let mut v = strs(&HEAD);
        v.extend(strs(&["-framerate", "25", "-start_number", "1", "-i"]));
        v.push(self.input());
        v.extend(strs(&[
            "-i",
            &a.display().to_string(),
            "-i",
            &b.display().to_string(),
        ]));
        v.extend(strs(&[
            "-filter_complex",
            filter,
            "-map",
            "0:v",
            "-map",
            "[aout]",
        ]));
        v.extend(strs(&[
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
        ]));
        v.push(self.dir.join("out.mp4").display().to_string());
        v
    }
}

#[test]
fn one_sound_needs_no_mix_and_webm_uses_opus() {
    let (r, a, _b) = audio_rig("audio1", 30);
    let mut o = r.opts("out.webm");
    o.audio = vec![AudioInput::new(&a)];
    let p = Plan::new(&o).unwrap();
    let at = p.args.iter().position(|x| x == "-filter_complex").unwrap();
    assert_eq!(
        p.args[at + 1],
        "[1:a]anull[a1];[a1]apad=whole_dur=1,atrim=end=1[aout]"
    );
    let s = p.args.join(" ");
    assert!(s.contains("-c:a libopus -b:a 128k"), "{s}");
    assert!(!s.contains("amix"));
    // the length is not whole: three decimals
    let (r, a, _) = audio_rig("audio3", 10);
    let mut o = r.opts("out.mp4");
    o.audio = vec![AudioInput::new(&a)];
    assert!(
        audio_filter(&o.audio, 10.0 / 30.0).ends_with("apad=whole_dur=0.333,atrim=end=0.333[aout]")
    );
}

#[test]
fn sound_is_checked() {
    let (r, a, b) = audio_rig("audiobad", 30); // one second
    let with = |f: &dyn Fn(&mut AudioInput)| {
        let mut x = AudioInput::new(&a);
        f(&mut x);
        let mut o = r.opts("out.mp4");
        o.audio = vec![x];
        o
    };
    assert!(err(&with(&|x| x.offset = 1.0)).contains("Audio 1: the start offset 1"));
    assert!(err(&with(&|x| x.offset = -0.1)).contains("start offset"));
    assert!(err(&with(&|x| x.volume = 10.5)).contains("volume 10.5"));
    assert!(err(&with(&|x| x.volume = -1.0)).contains("volume"));
    assert!(err(&with(&|x| x.fade_in = -1.0)).contains("fade_in cannot be negative"));
    assert!(err(&with(&|x| x.fade_out = -1.0)).contains("fade_out cannot be negative"));
    // fades longer than the sound plays
    assert!(
        err(&with(&|x| {
            x.offset = 0.5;
            x.fade_in = 0.3;
            x.fade_out = 0.3;
        }))
        .contains("do not fit")
    );
    assert!(
        Plan::new(&with(&|x| {
            x.offset = 0.5;
            x.fade_in = 0.25;
            x.fade_out = 0.25;
        }))
        .is_ok()
    );
    assert!(Plan::new(&with(&|x| x.volume = 10.0)).is_ok());
    // a file that is not there
    let mut o = r.opts("out.mp4");
    o.audio = vec![AudioInput::new(r.dir.join("nope.wav"))];
    let e = Plan::new(&o).unwrap_err();
    assert_eq!(e.code, "file_not_found");
    assert!(e.message.starts_with("Audio 1:"));
    // the second file is number 2
    o.audio = vec![AudioInput::new(&a), AudioInput::new(r.dir.join("nope.wav"))];
    assert!(err(&o).starts_with("Audio 2:"));
    // no sound with gif or a sequence or copy
    for (file, codec) in [
        ("g.gif", Codec::Gif),
        ("s_%04d.png", Codec::PngSequence),
        ("c.mkv", Codec::Copy),
    ] {
        let mut o = r.opts(file);
        o.codec = Some(codec);
        o.audio = vec![AudioInput::new(&b)];
        assert!(err(&o).contains("sound"), "{file}");
    }
}

#[test]
fn the_command_line_quotes_what_a_shell_would_read() {
    let r = rig("quote dir", 2);
    let p = Plan::new(&r.opts("out file.mp4")).unwrap();
    let line = p.command_line("ffmpeg");
    assert!(line.starts_with("ffmpeg -progress pipe:1 -nostats -hide_banner -loglevel error -n "));
    assert!(line.contains("'"), "{line}");
    assert!(line.ends_with("out file.mp4'"), "{line}");
    assert!(line.contains(" -c:v libx264 "));
}

#[test]
fn a_hardware_codec_has_a_software_twin_with_a_fitting_quality() {
    let r = rig("twin", 3);
    let mut o = r.opts("out.mkv");
    o.codec = Some(Codec::Av1Nvenc);
    o.crf = Some(100);
    o.preset = Some("p7".into());
    let soft = Plan::software_options(&o).unwrap();
    assert_eq!(soft.codec, Some(Codec::Av1));
    assert_eq!(soft.crf, None, "100 does not fit libsvtav1");
    assert_eq!(soft.preset, None);
    o.crf = Some(40);
    assert_eq!(Plan::software_options(&o).unwrap().crf, Some(40));
    o.codec = Some(Codec::H264Nvenc);
    assert_eq!(Plan::software_options(&o).unwrap().codec, Some(Codec::H264));
    o.codec = Some(Codec::HevcNvenc);
    assert_eq!(Plan::software_options(&o).unwrap().codec, Some(Codec::Hevc));
    o.codec = Some(Codec::Av1Vaapi);
    assert_eq!(Plan::software_options(&o).unwrap().codec, Some(Codec::Av1));
    o.codec = Some(Codec::H264);
    assert!(Plan::software_options(&o).is_none());
    o.codec = None;
    assert!(Plan::software_options(&o).is_none());
    assert!(Codec::H264Nvenc.is_hardware() && !Codec::H264.is_hardware());
}

#[test]
fn patterns_are_split_around_their_number() {
    assert_eq!(
        split_pattern("frame_%04d.png").unwrap(),
        ("frame_".to_owned(), 4, ".png".to_owned())
    );
    assert_eq!(
        split_pattern("%06d.jpg").unwrap(),
        (String::new(), 6, ".jpg".to_owned())
    );
    for bad in [
        "frame.png",
        "frame_%d.png",
        "f_%0d.png",
        "f_%04x.png",
        "f_%04d_%04d.png",
        "f_%010d.png",
    ] {
        assert!(split_pattern(bad).is_err(), "{bad}");
    }
}

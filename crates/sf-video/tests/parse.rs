#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Reading what ffmpeg and ffprobe print: progress blocks, the lists of encoders, muxers and
//! hardware methods, the JSON of ffprobe. The texts are copied from runs of ffmpeg 9.0.

use sf_video::detect::{parse_codec_list, parse_hwaccels, parse_muxers, parse_version, probe_args};
use sf_video::plan::Codec;
use sf_video::probe::parse_probe;
use sf_video::progress::{ProgressParser, parse_progress};

/// Two blocks as `-progress pipe:1` prints them: the first is in the middle of a run (with a
/// bitrate and a size, and the leading space ffmpeg puts in front of a speed), the last is the
/// end block of a real run.
const SAMPLE: &str = "frame=12
fps=24.50
stream_0_0_q=25.0
bitrate= 640.2kbits/s
total_size=48000
out_time_us=1200000
out_time_ms=1200000
out_time=00:00:01.200000
dup_frames=0
drop_frames=0
speed= 2.5x
progress=continue
frame=25
fps=0.00
stream_0_0_q=25.0
bitrate=N/A
total_size=N/A
out_time_us=2300000
out_time_ms=2300000
out_time=00:00:02.300000
dup_frames=0
drop_frames=0
speed=1.47e+03x
progress=end
";

#[test]
fn progress_blocks_become_percentages() {
    let p = parse_progress(SAMPLE, 50);
    assert_eq!(p.len(), 2);
    assert_eq!(p[0].frame, 12);
    assert_eq!(p[0].fps, 24.5);
    assert_eq!(p[0].out_time_us, 1_200_000);
    assert_eq!(p[0].speed, Some(2.5));
    assert_eq!(p[0].total_size, Some(48000));
    assert_eq!(p[0].total_frames, 50);
    // 12 of 50 pictures
    assert!((p[0].percent - 24.0).abs() < 1e-9);
    assert!(!p[0].done);
    assert_eq!(p[1].frame, 25);
    assert_eq!(p[1].speed, Some(1470.0));
    assert_eq!(p[1].total_size, None, "N/A is not a number");
    assert!((p[1].percent - 50.0).abs() < 1e-9);
    assert!(p[1].done);
}

#[test]
fn percentages_stop_at_one_hundred_and_need_a_total() {
    let p = parse_progress("frame=80\nprogress=continue\n", 50);
    assert_eq!(p[0].percent, 100.0);
    let p = parse_progress("frame=80\nprogress=continue\n", 0);
    assert_eq!(p[0].percent, 0.0);
    // a block that never ends gives nothing, and noise is skipped
    assert!(parse_progress("frame=3\nfps=2\nnonsense\n", 10).is_empty());
    assert!(parse_progress("progress=maybe\n", 10).is_empty());
    // the parser keeps values from block to block, a line at a time
    let mut q = ProgressParser::new(10);
    assert!(q.feed("frame=4").is_none());
    assert!(q.feed("speed=N/A").is_none());
    let r = q.feed("progress=continue").unwrap();
    assert_eq!((r.frame, r.speed), (4, None));
    let r = q.feed("progress=end").unwrap();
    assert_eq!(r.frame, 4, "an end block without new numbers keeps the old");
}

const ENCODERS: &str = "Encoders:
 V..... = Video
 A..... = Audio
 S..... = Subtitle
 .F.... = Frame-level multithreading
 ------
 V....D a64multi             Multicolor charset for Commodore 64 (codec a64_multi)
 V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)
 V....D h264_nvenc           NVIDIA NVENC H.264 encoder (codec h264)
 V..... libsvtav1            SVT-AV1(Scalable Video Technology for AV1) encoder (codec av1)
 A....D aac                  AAC (Advanced Audio Coding)
 A..X.D opus                 Opus
";

#[test]
fn the_encoder_list_gives_names_and_not_the_legend() {
    let e = parse_codec_list(ENCODERS);
    for name in [
        "a64multi",
        "libx264",
        "h264_nvenc",
        "libsvtav1",
        "aac",
        "opus",
    ] {
        assert!(e.contains(name), "{name}");
    }
    assert_eq!(e.len(), 6, "{e:?}: the legend lines (=) are not encoders");
    assert!(!e.contains("="));
    assert!(!e.contains("libx265"));
}

#[test]
fn muxers_hardware_methods_and_the_version() {
    let muxers = "Formats:
 D. = Demuxing supported
 .E = Muxing supported
 ---
  E 3g2             3GP2 (3GPP2 file format)
 D  aac             raw ADTS AAC (Advanced Audio Coding)
  E mp4             MP4 (MPEG-4 Part 14)
  E matroska,webm   Matroska
 DE mov,mp4,m4a     QuickTime / MOV
";
    let m = parse_muxers(muxers);
    assert!(m.contains("mp4") && m.contains("matroska") && m.contains("webm") && m.contains("mov"));
    assert!(!m.contains("aac"), "a reader is not a muxer");
    assert!(!m.contains("D."));
    let hw = "Hardware acceleration methods:\nvdpau\ncuda\nvaapi\n\n";
    assert_eq!(parse_hwaccels(hw), ["vdpau", "cuda", "vaapi"]);
    assert!(parse_hwaccels("nothing here").is_empty());
    assert_eq!(
        parse_version(
            "ffmpeg version n9.0.2 Copyright (c) 2000-2026 the FFmpeg developers\nbuilt with gcc"
        ),
        "n9.0.2"
    );
    assert_eq!(parse_version(""), "unknown");
}

#[test]
fn the_hardware_try_is_four_pictures_of_a_square_to_nothing() {
    let a = probe_args(Codec::H264Nvenc).join(" ");
    assert_eq!(
        a,
        "-hide_banner -loglevel error -f lavfi -i color=c=gray:s=256x256:r=25 -frames:v 4 -c:v h264_nvenc -f null -"
    );
    let v = probe_args(Codec::Av1Vaapi).join(" ");
    assert!(
        v.starts_with("-hide_banner -loglevel error -vaapi_device /dev/dri/renderD128 -f lavfi")
    );
    assert!(v.contains("-vf format=nv12,hwupload -c:v av1_vaapi -f null -"));
}

#[test]
fn ffprobe_json_is_made_tidy() {
    let json = r#"{"streams":[
      {"index":0,"codec_name":"h264","codec_type":"video","width":64,"height":48,"pix_fmt":"yuv420p",
       "r_frame_rate":"30/1","avg_frame_rate":"30/1","duration":"0.333333","nb_read_frames":"10"},
      {"index":1,"codec_name":"aac","codec_type":"audio","sample_rate":"44100","channels":2,"duration":"0.35"}],
     "format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"0.366000","size":"2048"}}"#;
    let v = parse_probe(json).unwrap();
    assert_eq!(v["format"], "mov,mp4,m4a,3gp,3g2,mj2");
    assert_eq!(v["duration"], 0.366);
    assert_eq!(v["bytes"], 2048.0);
    let s = &v["streams"];
    assert_eq!(s[0]["codec"], "h264");
    assert_eq!(s[0]["width"], 64);
    assert_eq!(s[0]["fps"], 30.0);
    assert_eq!(s[0]["frames"], 10.0);
    assert_eq!(s[1]["type"], "audio");
    assert_eq!(s[1]["sample_rate"], 44100.0);
    assert!(s[1]["fps"].is_null());
    assert!(parse_probe("not json").is_err());
}

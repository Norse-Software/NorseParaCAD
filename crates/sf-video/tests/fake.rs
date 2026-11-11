#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `video.*` through the command registry with a FAKE ffmpeg: a shell script that writes its
//! arguments to a file and prints a progress stream. Nothing real is encoded.

mod common;

use common::{empty_frames, scratch};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_video::commands::{VideoSession, register};
use sf_video::progress::Progress;
use std::cell::RefCell;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;

/// The tests write and start scripts; one at a time, so no half-closed file is ever started.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Rig {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: PathBuf,
    log: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

const SCRIPT: &str = r#"#!/bin/sh
LOG='@LOG@'; COUNT='@COUNT@'; MODE='@MODE@'
echo "$*" >> "$LOG"
case "$*" in
*-version*)
  echo "ffmpeg version fake-1.0 Copyright (c) the makers of the fake"; exit 0;;
*-hwaccels*)
  printf 'Hardware acceleration methods:\ncuda\nvaapi\n'; exit 0;;
*-muxers*)
  printf 'Formats:\n ---\n  E mp4 MP4\n  E matroska,webm Matroska\n  E mov QuickTime\n  E gif GIF\n'; exit 0;;
*-decoders*)
  printf 'Decoders:\n ------\n A....D flac FLAC\n A....D mp3 MP3\n A....D opus Opus\n'; exit 0;;
*-encoders*)
  printf 'Encoders:\n ------\n'
  for e in libx264 libx265 h264_nvenc hevc_nvenc av1_nvenc libsvtav1 libvpx-vp9 gif png aac libopus; do
    printf ' V....D %s  something\n' "$e"
  done
  exit 0;;
*lavfi*)
  case "$*" in *nvenc*)
    if [ "$MODE" = nvenc_fails ]; then echo "Cannot load libcuda.so.1" >&2; exit 1; fi;;
  esac
  exit 0;;
*-progress*)
  n=$(cat "$COUNT" 2>/dev/null || echo 0); n=$((n+1)); echo $n > "$COUNT"
  for last; do :; done
  case " $* " in *" -n "*)
    if [ -e "$last" ]; then echo "File '$last' already exists. Exiting." >&2; exit 1; fi;;
  esac
  if [ "$MODE" = fail_always ]; then
    echo partial > "$last"
    echo "Unknown encoder 'libx264'" >&2; echo "second line of the complaint" >&2; exit 3
  fi
  if [ "$MODE" = first_fails ] && [ "$n" -eq 1 ]; then
    echo partial > "$last"
    echo "OpenEncodeSessionEx failed: out of memory (10)" >&2; exit 1
  fi
  printf 'frame=5\nfps=10.0\nout_time_us=166666\nspeed=2x\nprogress=continue\n'
  printf 'frame=10\nfps=20.0\ntotal_size=5\nout_time_us=333333\nspeed=3x\nprogress=end\n'
  echo data > "$last"
  exit 0;;
esac
exit 0
"#;

fn rig(label: &str, mode: &str) -> Rig {
    rig_with(label, mode, SCRIPT)
}

fn rig_with(label: &str, mode: &str, template: &str) -> Rig {
    let guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch(label);
    let log = dir.join("calls.log");
    let script = dir.join("fake-ffmpeg");
    let text = template
        .replace("@LOG@", &log.display().to_string())
        .replace("@COUNT@", &dir.join("count").display().to_string())
        .replace("@MODE@", mode);
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    register(&mut r);
    let r = Rc::new(r);
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    s.ext::<VideoSession>().ffmpeg = Some(script.display().to_string());
    empty_frames(&dir, 10);
    Rig {
        r,
        s,
        dir,
        log,
        _guard: guard,
    }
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
    fn err(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        v["error"].clone()
    }
    /// The lines the fake was called with.
    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
    fn encode_calls(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|l| l.contains("-progress"))
            .collect()
    }
}

fn film(out: &str) -> Value {
    json!({"frames_dir": "frames", "output": out, "fps": 30})
}

#[test]
fn encode_runs_the_plan_and_reports_the_progress() {
    let mut r = rig("fake-ok", "ok");
    let heard: Rc<RefCell<Vec<Progress>>> = Rc::default();
    let h = Rc::clone(&heard);
    r.s.ext::<VideoSession>().on_progress = Some(Rc::new(move |p| h.borrow_mut().push(p.clone())));
    let v = r.ok("video.encode", film("out.mp4"));
    let res = &v["result"];
    assert_eq!(res["encoder"], "libx264");
    assert_eq!(res["codec"], "h264");
    assert_eq!(res["container"], "mp4");
    assert_eq!(res["frames_encoded"], 10);
    assert_eq!(res["expected_frames"], 10);
    assert_eq!(res["bytes"], 5, "the fake wrote 'data' and a line break");
    assert_eq!(res["used_fallback"], false);
    assert!(res["seconds"].as_f64().unwrap() >= 0.0);
    assert_eq!(
        res["output"].as_str().unwrap(),
        r.dir.join("out.mp4").display().to_string()
    );
    // the progress reached the listener: 5 of 10 pictures, then all
    let heard = heard.borrow().clone();
    assert_eq!(heard.len(), 2);
    assert_eq!(
        (heard[0].frame, heard[0].percent, heard[0].done),
        (5, 50.0, false)
    );
    assert_eq!(
        (heard[1].frame, heard[1].percent, heard[1].done),
        (10, 100.0, true)
    );
    assert_eq!(heard[1].speed, Some(3.0));
    assert_eq!(r.s.ext::<VideoSession>().last.as_ref().unwrap().frame, 10);
    // what the fake was given is exactly what video.plan says
    let plan = r.ok("video.plan", film("other.mp4"));
    let calls = r.encode_calls();
    assert_eq!(calls.len(), 1);
    let args: Vec<String> = plan["result"]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().replace("other.mp4", "out.mp4"))
        .collect();
    assert_eq!(calls[0], args.join(" "));
    assert!(
        calls[0]
            .starts_with("-progress pipe:1 -nostats -hide_banner -loglevel error -n -framerate 30")
    );
    // the output is there now, so a second run is refused until overwrite
    let e = r.err("video.encode", film("out.mp4"));
    assert_eq!(e["code"], "file_exists");
    let mut again = film("out.mp4");
    again["overwrite"] = json!(true);
    r.ok("video.encode", again);
    assert!(r.encode_calls()[1].contains(" -y "));
}

#[test]
fn a_failed_run_shows_what_ffmpeg_said_and_leaves_no_file() {
    let mut r = rig("fake-fail", "fail_always");
    let e = r.err("video.encode", film("out.mp4"));
    assert_eq!(e["code"], "encode_failed");
    let m = e["message"].as_str().unwrap();
    assert!(m.starts_with("ffmpeg stopped with exit code 3: "), "{m}");
    assert!(m.contains("Unknown encoder 'libx264'"), "{m}");
    assert!(m.contains("second line of the complaint"), "{m}");
    assert!(!r.dir.join("out.mp4").exists());
    // a software encoder is not tried again
    assert_eq!(r.encode_calls().len(), 1);
}

#[test]
fn a_hardware_encoder_that_fails_is_replaced_once_by_the_software_one() {
    let mut r = rig("fake-fallback", "first_fails");
    let mut args = film("out.mp4");
    args["codec"] = json!("h264_nvenc");
    let v = r.ok("video.encode", args);
    let res = &v["result"];
    assert_eq!(res["used_fallback"], true);
    assert_eq!(res["encoder"], "libx264");
    assert_eq!(res["codec"], "h264");
    assert_eq!(res["frames_encoded"], 10);
    let w = v["warnings"][0].as_str().unwrap();
    assert!(w.contains("h264_nvenc did not work here"), "{w}");
    assert!(w.contains("OpenEncodeSessionEx failed"), "{w}");
    assert!(w.contains("libx264 was used instead"), "{w}");
    let calls = r.encode_calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].contains("-c:v h264_nvenc"));
    assert!(calls[1].contains("-c:v libx264 -preset medium -crf 20"));
    assert!(!calls[1].contains("nvenc"));
    assert!(r.dir.join("out.mp4").exists());
}

#[test]
fn without_fallback_the_hardware_failure_is_the_answer() {
    let mut r = rig("fake-nofallback", "first_fails");
    let mut args = film("out.mp4");
    args["codec"] = json!("h264_nvenc");
    args["fallback"] = json!(false);
    let e = r.err("video.encode", args);
    assert_eq!(e["code"], "encode_failed");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("exit code 1: OpenEncodeSessionEx failed")
    );
    assert_eq!(r.encode_calls().len(), 1);
}

#[test]
fn when_the_software_encoder_fails_too_both_complaints_are_shown() {
    let mut r = rig("fake-both", "fail_always");
    let mut args = film("out.mp4");
    args["codec"] = json!("hevc_nvenc");
    let e = r.err("video.encode", args);
    let m = e["message"].as_str().unwrap();
    assert!(m.starts_with("hevc_nvenc failed ("), "{m}");
    assert!(m.contains("and so did libx265"), "{m}");
    assert_eq!(r.encode_calls().len(), 2);
    assert!(!r.dir.join("out.mp4").exists());
}

#[test]
fn a_missing_ffmpeg_says_how_to_get_it() {
    let mut r = rig("fake-missing", "ok");
    r.s.ext::<VideoSession>().ffmpeg = Some("/nonexistent-folder/ffmpeg".into());
    let e = r.err("video.encode", film("out.mp4"));
    assert_eq!(e["code"], "ffmpeg_missing");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("/nonexistent-folder/ffmpeg")
    );
    assert!(e["hint"].as_str().unwrap().contains("Install ffmpeg"));
    assert!(e["hint"].as_str().unwrap().contains("NORSE_PARACAD_FFMPEG"));
    let e = r.err("video.encoders", json!({}));
    assert_eq!(e["code"], "ffmpeg_missing");
}

#[test]
fn encoders_lists_what_is_there_and_tries_the_hardware_once() {
    let mut r = rig("fake-encoders", "nvenc_fails");
    let v = r.ok("video.encoders", json!({}));
    let res = &v["result"];
    assert_eq!(res["version"], "fake-1.0");
    let find = |codec: &str| -> Value {
        res["encoders"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["codec"] == codec)
            .unwrap()
            .clone()
    };
    let x264 = find("h264");
    assert_eq!(x264["present"], true);
    assert_eq!(x264["hardware"], false);
    assert!(x264["hardware_ok"].is_null());
    let nv = find("h264_nvenc");
    assert_eq!(nv["present"], true);
    assert_eq!(nv["hardware"], true);
    assert_eq!(nv["hardware_ok"], false);
    assert_eq!(nv["note"], "Cannot load libcuda.so.1");
    // not in the fake's list: not present, and not tried
    let aom = find("av1_aom");
    assert_eq!(aom["present"], false);
    let vaapi = find("av1_vaapi");
    assert_eq!(vaapi["present"], false);
    assert!(vaapi["hardware_ok"].is_null());
    let usable: Vec<&str> = res["usable"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(usable.contains(&"h264") && usable.contains(&"vp9") && usable.contains(&"gif"));
    assert!(!usable.contains(&"h264_nvenc") && !usable.contains(&"av1_aom"));
    assert_eq!(res["containers"]["mp4"], true);
    assert_eq!(res["containers"]["matroska"], true);
    assert_eq!(res["audio_decoders"], json!(["flac", "mp3", "opus"]));
    assert_eq!(res["audio_encoders"], json!(["aac", "libopus"]));
    assert_eq!(res["hwaccels"], json!(["cuda", "vaapi"]));
    // the tries are remembered: a second call runs nothing
    let tries = r.calls().iter().filter(|l| l.contains("lavfi")).count();
    assert_eq!(tries, 3, "h264_nvenc, hevc_nvenc and av1_nvenc, once each");
    let before = r.calls().len();
    r.ok("video.encoders", json!({}));
    assert_eq!(r.calls().len(), before);
    r.ok("video.encoders", json!({"refresh": true}));
    assert!(r.calls().len() > before);
}

#[test]
fn plan_is_a_dry_run_and_the_output_stays_in_the_project() {
    let mut r = rig("fake-plan", "ok");
    let mut a = film("out.mkv");
    a["codec"] = json!("hevc");
    a["crf"] = json!(26);
    a["width"] = json!(640);
    a["height"] = json!(360);
    let v = r.ok("video.plan", a);
    let res = &v["result"];
    assert_eq!(res["encoder"], "libx265");
    assert_eq!(res["container"], "mkv");
    assert_eq!(res["frames"], 10);
    assert_eq!(res["expected_frames"], 10);
    assert!((res["duration"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-9);
    assert_eq!(res["size"], json!([640, 360]));
    assert_eq!(res["has_audio"], false);
    let line = res["command"].as_str().unwrap();
    assert!(line.starts_with(&format!(
        "{} -progress pipe:1",
        r.dir.join("fake-ffmpeg").display()
    )));
    assert!(line.contains(
        "-c:v libx265 -preset medium -crf 26 -pix_fmt yuv420p -vf scale=640:360:flags=lanczos"
    ));
    assert_eq!(r.calls().len(), 0, "a plan runs nothing");
    // the same checks as the real thing
    let mut bad = film("out.webm");
    bad["codec"] = json!("h264");
    let e = r.err("video.plan", bad);
    assert_eq!(e["code"], "invalid_input");
    // outside the project
    let e = r.err("video.plan", film("../escaped.mp4"));
    assert_eq!(e["code"], "outside_project");
    let e = r.err("video.encode", film("../escaped.mp4"));
    assert_eq!(e["code"], "outside_project");
    assert_eq!(r.calls().len(), 0);
    // unknown words are refused, not ignored
    let mut typo = film("out.mp4");
    typo["codecc"] = json!("h264");
    assert_eq!(r.err("video.plan", typo)["code"], "invalid_input");
    // a warning from the plan comes back
    let mut odd = film("out.mp4");
    odd["width"] = json!(63);
    odd["height"] = json!(48);
    odd["round_size"] = json!(true);
    let v = r.ok("video.plan", odd);
    assert!(
        v["warnings"][0]
            .as_str()
            .unwrap()
            .contains("rounded up to 64")
    );
}

#[test]
fn audio_paths_are_read_inside_or_outside_the_project() {
    let mut r = rig("fake-audio", "ok");
    std::fs::write(r.dir.join("music.wav"), b"x").unwrap();
    let mut a = film("out.mp4");
    a["audio"] = json!([{"path": "music.wav", "offset": 0.1, "volume": 0.8, "fade_out": 0.1}]);
    let v = r.ok("video.plan", a);
    assert_eq!(v["result"]["has_audio"], true);
    let line = v["result"]["command"].as_str().unwrap();
    assert!(
        line.contains("adelay=100:all=1,volume=0.8,afade=t=out:st=0.233:d=0.1"),
        "{line}"
    );
    let mut a = film("out.mp4");
    a["audio"] = json!([{"path": "missing.wav"}]);
    assert_eq!(r.err("video.plan", a)["code"], "file_not_found");
}

#[test]
fn the_commands_are_marked_and_described_with_a_working_example() {
    let mut r = rig("fake-meta", "ok");
    let specs = r.r.specs().to_vec();
    let get = |n: &str| specs.iter().find(|c| c.name == n).unwrap();
    assert!(get("video.encode").writes_files);
    assert_eq!(get("video.encode").kind.as_str(), "session");
    for n in ["video.encoders", "video.plan", "video.probe"] {
        assert!(!get(n).writes_files, "{n}");
        assert_eq!(get(n).kind.as_str(), "read", "{n}");
    }
    for n in [
        "video.encoders",
        "video.plan",
        "video.encode",
        "video.probe",
    ] {
        let c = get(n);
        assert!(c.description.contains("Example: {"), "{n}");
        let ex = c
            .description
            .rsplit("Example: ")
            .next()
            .unwrap()
            .trim_end_matches('.');
        serde_json::from_str::<Value>(ex).unwrap_or_else(|e| panic!("{n}: {e}: {ex}"));
        assert!(c.input_schema.to_string().contains("properties") || n == "video.encoders");
        assert!(c.description.is_ascii(), "{n}");
    }
    // the example of the plan is accepted as input (only the folder is missing)
    let ex = get("video.plan")
        .description
        .rsplit("Example: ")
        .next()
        .unwrap()
        .trim_end_matches('.')
        .to_owned();
    let ex: Value = serde_json::from_str(&ex).unwrap();
    // the example runs as it stands (the rig has a folder of pictures named frames)
    let v = r.ok("video.plan", ex);
    assert_eq!(v["result"]["container"], "mp4");
}

#[test]
fn probe_uses_the_probe_program() {
    let mut r = rig("fake-probe", "ok");
    let script = r.dir.join("fake-ffprobe");
    std::fs::write(
        &script,
        "#!/bin/sh\necho \"$*\" > '@LOG@'\nprintf '{\"streams\":[{\"index\":0,\"codec_name\":\"vp9\",\"codec_type\":\"video\",\"width\":64,\"height\":48,\"avg_frame_rate\":\"10/1\",\"nb_read_frames\":\"10\"}],\"format\":{\"format_name\":\"matroska,webm\",\"duration\":\"1.0\",\"size\":\"900\"}}'\n"
            .replace("@LOG@", &r.dir.join("probe.log").display().to_string()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    r.s.ext::<VideoSession>().ffprobe = Some(script.display().to_string());
    std::fs::write(r.dir.join("x.webm"), b"x").unwrap();
    let v = r.ok(
        "video.probe",
        json!({"path": "x.webm", "count_frames": true}),
    );
    assert_eq!(v["result"]["streams"][0]["codec"], "vp9");
    assert_eq!(v["result"]["streams"][0]["frames"], 10.0);
    assert_eq!(v["result"]["duration"], 1.0);
    let seen = std::fs::read_to_string(r.dir.join("probe.log")).unwrap();
    assert!(
        seen.starts_with("-v error -print_format json -show_format -show_streams -count_frames "),
        "{seen}"
    );
    assert!(seen.trim_end().ends_with("x.webm"));
}

// ------------------------------------------------------------------ progress file and cancel

/// A slow fake (bash, for `read -t`): a block every `@GAP@` seconds, `@N@` blocks, the last one
/// `end`. In `slow_q` it listens to its input and stops at a `q`; in `slow_deaf` it does not.
const SLOW: &str = r#"#!/bin/bash
LOG='@LOG@'; MODE='@MODE@'
echo "$*" >> "$LOG"
for last; do :; done
case "$last" in
*%04d*) for k in 1 2 3; do echo x > "$(echo "$last" | sed "s/%04d/000$k/")"; done;;
*) echo partial > "$last";;
esac
n=@N@
i=1
while [ $i -le $n ]; do
  if [ $i -eq $n ]; then st=end; else st=continue; fi
  printf 'frame=%d\nfps=25.0\nout_time_us=%d\nspeed=1.5x\nprogress=%s\n' $i $((i*100000)) $st
  if [ "$MODE" = slow_q ]; then
    if read -t @GAP@ line && [ "$line" = q ]; then echo quit >> "$LOG"; exit 255; fi
  else
    sleep @GAP@
  fi
  i=$((i+1))
done
echo data > "$last"
exit 0
"#;

fn slow(label: &str, mode: &str, n: u32, gap: &str) -> Rig {
    let t = SLOW.replace("@N@", &n.to_string()).replace("@GAP@", gap);
    let mut r = rig_with(label, mode, &t);
    // the fake counts to `n`; the plan expects the pictures of the folder
    std::fs::remove_dir_all(r.dir.join("frames")).unwrap();
    common::empty_frames(&r.dir, n);
    r.s.ext::<VideoSession>().on_progress = None;
    r
}

/// Every different content the file has while `f` runs (polled every 5 ms).
fn watch<T>(path: &std::path::Path, f: impl FnOnce() -> T) -> (T, Vec<Value>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    let stop = Arc::new(AtomicBool::new(false));
    let p = path.to_path_buf();
    let st = Arc::clone(&stop);
    let t = std::thread::spawn(move || {
        let mut seen: Vec<Value> = Vec::new();
        loop {
            let stopping = st.load(Ordering::SeqCst);
            if let Ok(text) = std::fs::read_to_string(&p) {
                let v: Value = serde_json::from_str(&text)
                    .unwrap_or_else(|e| panic!("a half-written progress file: {e}: {text:?}"));
                if seen.last() != Some(&v) {
                    seen.push(v);
                }
            }
            if stopping {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        seen
    });
    let out = f();
    std::thread::sleep(std::time::Duration::from_millis(30));
    stop.store(true, Ordering::SeqCst);
    (out, t.join().unwrap())
}

use std::sync::Arc;

#[test]
fn the_progress_file_follows_the_run_with_rising_percent_and_ends_with_done() {
    // 10 blocks, 0.25 s apart: 10, 20 ... 100 percent
    let mut r = slow("fake-prog", "slow", 10, "0.25");
    let file = r.dir.join("progress.json");
    let mut a = film("out.mp4");
    a["progress_file"] = json!("progress.json");
    let (v, seen) = watch(&file, || r.ok("video.encode", a));
    assert_eq!(v["result"]["frames_encoded"], 10);
    assert!(seen.len() >= 5, "several updates: {seen:?}");
    let pct: Vec<f64> = seen
        .iter()
        .map(|x| x["percent"].as_f64().unwrap())
        .collect();
    assert!(pct.windows(2).all(|w| w[0] <= w[1]), "rising: {pct:?}");
    assert!(pct[0] < 50.0, "the first update is early: {pct:?}");
    let first = &seen[0];
    assert_eq!(first["state"], "running");
    let last = seen.last().unwrap();
    assert_eq!(last["state"], "done");
    assert_eq!(last["percent"], 100.0);
    assert_eq!(last["frame"], 10);
    // a running update has the numbers of its block: frame k is k * 10 percent, fps 25, speed 1.5,
    // out_time_us = k * 100000 microseconds = k / 10 seconds
    for x in seen.iter().filter(|x| x["state"] == "running") {
        let k = x["frame"].as_u64().unwrap() as f64;
        assert_eq!(x["percent"].as_f64().unwrap(), k * 10.0, "{x}");
        assert_eq!(x["fps"], 25.0);
        assert_eq!(x["speed"], 1.5);
        assert!(
            (x["out_time_s"].as_f64().unwrap() - k / 10.0).abs() < 1e-9,
            "{x}"
        );
    }
    // the temporary file of the atomic write is gone
    assert!(!r.dir.join("progress.json.tmp").exists());
}

#[test]
fn the_progress_file_is_written_at_most_ten_times_a_second() {
    // 40 blocks, 25 ms apart: one second. At 10 a second that is about 10 writes (plus the last).
    let mut r = slow("fake-rate", "slow", 40, "0.025");
    let file = r.dir.join("progress.json");
    let mut a = film("out.mp4");
    a["progress_file"] = json!("progress.json");
    let (_, seen) = watch(&file, || r.ok("video.encode", a));
    assert!(
        (4..=14).contains(&seen.len()),
        "{} different contents",
        seen.len()
    );
}

#[test]
fn without_a_progress_file_nothing_is_written() {
    let mut r = rig("fake-noprog", "ok");
    r.ok("video.encode", film("out.mp4"));
    let mut names: Vec<String> = std::fs::read_dir(&r.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["calls.log", "count", "fake-ffmpeg", "frames", "out.mp4"]
    );
}

#[test]
fn a_failed_run_says_failed_in_the_progress_file_and_a_fallback_does_not() {
    let mut r = rig("fake-prog-fail", "fail_always");
    let mut a = film("out.mp4");
    a["progress_file"] = json!("p.json");
    r.err("video.encode", a);
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(r.dir.join("p.json")).unwrap()).unwrap();
    assert_eq!(v["state"], "failed");
    drop(r); // the rigs take turns
    // the hardware encoder fails, the software one works: the file never says failed
    let mut r = rig("fake-prog-fb", "first_fails");
    let mut a = film("out.mp4");
    a["codec"] = json!("h264_nvenc");
    a["progress_file"] = json!("p.json");
    let (_, seen) = watch(&r.dir.join("p.json"), || r.ok("video.encode", a));
    assert!(seen.iter().all(|x| x["state"] != "failed"), "{seen:?}");
    assert_eq!(seen.last().unwrap()["state"], "done");
}

#[test]
fn a_cancel_file_stops_a_slow_run_within_a_second_and_removes_the_film() {
    // 40 blocks 0.25 s apart would take 10 s; the fake quits when it is sent q
    let mut r = slow("fake-cancel", "slow_q", 40, "0.25");
    let cancel = r.dir.join("stop.flag");
    let mut a = film("out.mp4");
    a["progress_file"] = json!("progress.json");
    a["cancel_file"] = json!("stop.flag");
    let c = cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        std::fs::write(&c, b"x").unwrap();
        std::time::Instant::now()
    });
    let e = r.err("video.encode", a);
    let back = std::time::Instant::now();
    let asked = t.join().unwrap();
    assert!(
        back - asked < std::time::Duration::from_millis(1000),
        "{:?}",
        back - asked
    );
    assert_eq!(e["code"], "cancelled");
    assert_eq!(e["message"], "The film was cancelled.");
    assert!(!r.dir.join("out.mp4").exists(), "the half film is removed");
    assert!(!cancel.exists(), "the cancel file is used up");
    // the fake got the q (not a kill)
    assert!(r.calls().iter().any(|l| l == "quit"), "{:?}", r.calls());
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(r.dir.join("progress.json")).unwrap())
            .unwrap();
    assert_eq!(v["state"], "cancelled");
    assert!(v["percent"].as_f64().unwrap() < 100.0);
    // the next run works at once (a hardware encoder is not retried after a cancel either)
    assert_eq!(r.encode_calls().len(), 1);
}

#[test]
fn a_program_that_does_not_listen_is_killed_after_two_seconds() {
    let mut r = slow("fake-deaf", "slow_deaf", 100, "0.2");
    std::fs::write(r.dir.join("stop.flag"), b"x").unwrap();
    // a cancel file from before the run does not count
    let mut a = film("out.mp4");
    a["cancel_file"] = json!("stop.flag");
    a["codec"] = json!("h264_nvenc");
    let started = std::time::Instant::now();
    let c = r.dir.join("stop.flag");
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        std::fs::write(&c, b"x").unwrap();
    });
    let e = r.err("video.encode", a);
    t.join().unwrap();
    let took = started.elapsed();
    assert_eq!(e["code"], "cancelled");
    // asked at 0.5 s, killed 2 s later
    assert!(
        took >= std::time::Duration::from_millis(2400)
            && took < std::time::Duration::from_millis(3500),
        "{took:?}"
    );
    assert!(!r.dir.join("out.mp4").exists());
    assert_eq!(
        r.encode_calls().len(),
        1,
        "no software retry after a cancel"
    );
}

#[test]
fn a_cancel_file_from_an_earlier_run_does_not_stop_the_next_one() {
    let mut r = rig("fake-stale", "ok");
    std::fs::write(r.dir.join("stop.flag"), b"x").unwrap();
    let mut a = film("out.mp4");
    a["cancel_file"] = json!("stop.flag");
    r.ok("video.encode", a);
    assert!(r.dir.join("out.mp4").exists());
    assert!(!r.dir.join("stop.flag").exists());
}

#[test]
fn the_progress_and_cancel_files_must_be_inside_the_project() {
    let mut r = rig("fake-paths", "ok");
    let mut a = film("out.mp4");
    a["progress_file"] = json!("../outside-progress.json");
    assert_eq!(r.err("video.encode", a)["code"], "outside_project");
    let mut a = film("out.mp4");
    a["cancel_file"] = json!("../outside-cancel");
    assert_eq!(r.err("video.encode", a)["code"], "outside_project");
    assert_eq!(r.calls().len(), 0);
}

#[test]
fn a_cancelled_picture_sequence_leaves_none_of_its_numbered_files() {
    let mut r = slow("fake-cancel-seq", "slow_q", 40, "0.25");
    // an older file with another name stays
    std::fs::write(r.dir.join("keep.png"), b"x").unwrap();
    let mut a = film("seq_%04d.png");
    a["codec"] = json!("png_sequence");
    a["cancel_file"] = json!("stop.flag");
    let c = r.dir.join("stop.flag");
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        std::fs::write(&c, b"x").unwrap();
    });
    let e = r.err("video.encode", a);
    t.join().unwrap();
    assert_eq!(e["code"], "cancelled");
    for k in 1..=3 {
        assert!(
            !r.dir.join(format!("seq_000{k}.png")).exists(),
            "seq_000{k}.png"
        );
    }
    assert!(r.dir.join("keep.png").exists());
}

#[test]
fn a_run_that_ends_well_says_100_percent_even_when_the_last_block_was_less() {
    // the fake reports 5 pictures of the 10 in the folder, and then ends
    let t = SLOW.replace("@N@", "5").replace("@GAP@", "0.02");
    let mut r = rig_with("fake-early-done", "slow", &t);
    let mut a = film("out.mp4");
    a["progress_file"] = json!("p.json");
    r.ok("video.encode", a);
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(r.dir.join("p.json")).unwrap()).unwrap();
    assert_eq!(v["state"], "done");
    assert_eq!(v["frame"], 5);
    assert_eq!(v["percent"], 100.0);
}

#[test]
fn a_cancel_is_seen_quickly_even_when_ffmpeg_is_silent() {
    // one block, then two seconds of nothing: the cancel file is looked for on a timer, not only
    // when a line comes
    let mut r = slow("fake-quiet", "slow_q", 3, "2");
    let mut a = film("out.mp4");
    a["cancel_file"] = json!("stop.flag");
    let c = r.dir.join("stop.flag");
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        std::fs::write(&c, b"x").unwrap();
        std::time::Instant::now()
    });
    let e = r.err("video.encode", a);
    let back = std::time::Instant::now();
    let asked = t.join().unwrap();
    assert_eq!(e["code"], "cancelled");
    assert!(
        back - asked < std::time::Duration::from_millis(600),
        "{:?}",
        back - asked
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The film part of the Render window done with the mouse: frames are drawn from an animation of a
//! box that grows, and put together into an MP4, a WebM and a GIF, with and without sound, through
//! the lists and boxes of the window. What comes out is read back with `video.probe` (ffprobe):
//! the codec, the size, the number of pictures and the length, worked out here from the animation
//! (1 second at 10 pictures a second is 11 pictures, 1.1 seconds). Tests that need ffmpeg say so and
//! stop when it is not installed; the graphics card is not needed (the processor's encoders are
//! chosen from the list). (F15.2.)

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// The index of the View tab among the tabs of a part.
const VIEW_TAB: usize = 4;

fn have_ffmpeg() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn window() -> (Harness<'static, App>, PathBuf) {
    build(true)
}

/// The window with a part and an animation; with or without a project folder for the session.
fn build(with_project: bool) -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-film-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        with_project.then(|| project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "param.set",
        json!({"name": "w", "expression": "40", "unit": ""}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    // an animation of one second at 10 pictures a second: the box grows from 40 to 80
    call(
        &h,
        "anim.create",
        json!({"name": "Grow", "fps": 10, "duration": 1}),
    );
    for (t, w) in [(0.0, 40), (1.0, 80)] {
        call(
            &h,
            "anim.key_set",
            json!({"target": {"kind": "parameter", "name": "w"}, "time": t, "value": w}),
        );
    }
    h.run_steps(3);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(120), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn ribbon(h: &mut Harness<'static, App>, label: &str) {
    h.state_mut().shell.ribbon_tab = VIEW_TAB;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn in_window<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the {label} button"))
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

/// The Render window open, ffmpeg asked, the frames of the animation drawn into `folder`.
fn frames(h: &mut Harness<'static, App>, folder: &str, quick: bool) {
    ribbon(h, "Render");
    settle(h, "ffmpeg's answer", |a| a.shell.video.usable.is_some());
    choose(h, "Picture size", "640 x 480");
    choose(h, "Picture quality", "Draft (1 rays a pixel)");
    type_in(h, "Frames folder", folder);
    if quick {
        tick(h, "Quick look");
    }
    in_window(h, "Render frames").click();
    h.run_steps(2);
    settle(h, "the frames", |a| !a.shell.picture_ui.sequence_busy);
    h.run_steps(4);
    assert!(h.state().shell.picture_ui.sequence_error.is_none());
}

/// Scroll the Render window so that the button can be seen, and click it (the window has
/// grown taller than the screen, so the film part can be below the visible part).
fn press(h: &mut Harness<'static, App>, label: &str) {
    in_window(h, label).scroll_to_me();
    h.run_steps(3);
    in_window(h, label).click();
}

/// Press Make film and wait for the answer.
fn make(h: &mut Harness<'static, App>) {
    let before = h.state().shell.video.answers;
    press(h, "Make film");
    h.run_steps(2);
    settle(h, "the film", |a| a.shell.video.answers > before);
    h.run_steps(4);
}

fn probe(h: &Harness<'static, App>, path: &str) -> Value {
    call(
        h,
        "video.probe",
        json!({"path": path, "count_frames": true}),
    )["result"]
        .clone()
}

fn video_stream(p: &Value) -> Value {
    p["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["type"] == "video" || s["codec_type"] == "video")
        .unwrap_or_else(|| panic!("a video stream in {p}"))
        .clone()
}

fn usable(h: &Harness<'static, App>, codec: &str) -> bool {
    h.state()
        .shell
        .video
        .usable
        .as_ref()
        .is_some_and(|u| u.iter().any(|c| c == codec))
}

#[test]
fn an_mp4_is_made_from_the_frames_with_the_processors_encoder_and_read_back() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    frames(&mut h, "frames_v", false);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    // the list offers what works here, and the film part says which program it asked
    h.get_by_label_contains("ffmpeg");
    choose(&mut h, "Film encoder", "H.264 (processor)");
    choose(&mut h, "Film quality", "Good");
    make(&mut h);
    let a = h.state().shell.video.last_args.clone().unwrap();
    assert_eq!(a["codec"], json!("h264"));
    assert_eq!(a["crf"], json!(23));
    // the frames a second of the animation: 10
    assert_eq!(a["fps"], json!(10.0));
    assert!(a["frames_dir"].as_str().unwrap().ends_with("frames_v"));
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    let (path, bytes, _, n, enc) = h.state().shell.video.result.clone().expect("a film");
    assert!(path.ends_with("frames_v.mp4"), "{path}");
    assert!(bytes > 1000, "{bytes}");
    assert_eq!(n, 11);
    assert_eq!(enc, "libx264");
    h.get_by_label_contains("Film made:");
    h.get_by_label_contains("film length 1.1 s, encoded in");
    // read back: H.264, 640 x 480, 11 pictures, 11 / 10 = 1.1 seconds
    let p = probe(&h, "frames_v.mp4");
    let v = video_stream(&p);
    assert_eq!(v["codec"], json!("h264"));
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(640), Some(480))
    );
    assert_eq!(v["frames"].as_f64(), Some(11.0), "{p}");
    assert!((p["duration"].as_f64().unwrap() - 1.1).abs() < 0.11, "{p}");
    assert!(dir.join("frames_v.mp4").exists());
}

#[test]
fn a_web_film_is_offered_only_the_encoders_it_can_hold_and_a_gif_has_no_quality() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, _) = window();
    frames(&mut h, "frames_w", false);
    if !usable(&h, "vp9") {
        eprintln!("libvpx is not usable here: skipped");
        return;
    }
    choose(&mut h, "Film format", "WebM");
    // H.264 is not on the list of a WebM; VP9 is
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Film encoder")
        .click();
    h.run_steps(3);
    assert!(h.query_all_by_label("H.264 (processor)").next().is_none());
    assert!(h.query_all_by_label("VP9 (processor)").next().is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(
        h.state().shell.picture_ui.open,
        "Esc closed the list, not the window"
    );
    choose(&mut h, "Film encoder", "VP9 (processor)");
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    let v = video_stream(&probe(&h, "frames_w.webm"));
    assert_eq!(v["codec"], json!("vp9"));
    assert_eq!(v["frames"].as_f64(), Some(11.0));
    // a GIF: no quality number is sent, and the film is a GIF of the same 11 pictures
    choose(&mut h, "Film format", "GIF");
    make(&mut h);
    let a = h.state().shell.video.last_args.clone().unwrap();
    assert!(a.get("crf").is_none(), "{a}");
    assert_eq!(a["codec"], json!("gif"));
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    let v = video_stream(&probe(&h, "frames_w.gif"));
    assert_eq!(v["codec"], json!("gif"));
    assert_eq!(v["frames"].as_f64(), Some(11.0));
}

#[test]
fn a_sound_file_is_mixed_in_with_its_volume_and_fade_and_cut_to_the_length_of_the_film() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    frames(&mut h, "frames_a", false);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    // a sound of 3 seconds, longer than the film
    let wav = dir.join("tone.wav");
    let ok = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
        .arg("sine=frequency=440:duration=3")
        .arg("-y")
        .arg(&wav)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    choose(&mut h, "Film encoder", "H.264 (processor)");
    type_in(&mut h, "Film sound file", wav.to_str().unwrap());
    type_in(&mut h, "Film sound volume", "50");
    type_in(&mut h, "Film sound fade out", "0.3");
    make(&mut h);
    let a = h.state().shell.video.last_args.clone().unwrap();
    assert_eq!(a["audio"][0]["volume"], json!(0.5));
    assert_eq!(a["audio"][0]["fade_out"], json!(0.3));
    assert!(
        a["audio"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("tone.wav")
    );
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    let p = probe(&h, "frames_a.mp4");
    let streams = p["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 2, "{p}");
    let audio = streams
        .iter()
        .find(|s| s["type"] == "audio" || s["codec_type"] == "audio")
        .expect("an audio stream");
    // the sound is cut to the length of the film, 1.1 s (the 3 s file is not longer)
    let d = audio["duration"].as_f64().unwrap();
    assert!((d - 1.1).abs() < 0.15, "audio {d}");
    // a wrong volume is refused in the window before anything is sent
    type_in(&mut h, "Film sound volume", "loud");
    tick(&mut h, "Replace film");
    let before = h.state().shell.video.answers;
    press(&mut h, "Make film");
    h.run_steps(4);
    assert_eq!(h.state().shell.video.answers, before, "nothing was sent");
    assert!(
        h.state()
            .shell
            .video
            .error
            .clone()
            .unwrap()
            .contains("volume")
    );
}

#[test]
fn frames_with_a_gap_are_flagged_before_the_film_is_asked_for_and_the_message_goes_with_new_frames()
{
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    // quick look draws frames 1, 6 and 11: there is a gap after the first
    frames(&mut h, "frames_g", true);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    choose(&mut h, "Film encoder", "H.264 (processor)");
    h.run_steps(3);
    // the window says so before anything fails, and Make film is grey
    h.get_all_by_label_contains("Quick look frames have gaps: switch Quick look off")
        .next()
        .expect("the note by Make film");
    assert!(in_window(&h, "Make film").accesskit_node().is_disabled());
    assert!(h.state().shell.video.last_args.is_none());
    // the command still names the first number that is missing, with the file it should have been
    let r = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "video.encode",
        json!({"frames_dir": dir.join("frames_g").display().to_string(),
                   "output": dir.join("g.mp4").display().to_string(), "fps": 10}),
    );
    let e = r["error"]["message"].as_str().unwrap();
    assert!(
        e.contains("Frame 2 is missing") && e.contains("frame_0002.png"),
        "{e}"
    );
    // a red message about these frames goes when the frames are made again
    h.state_mut().shell.video.error = Some("Frame 2 is missing".into());
    h.state_mut().shell.video.request_folder = Some(h.state().shell.frames_folder());
    h.run_steps(3);
    h.get_by_label_contains("Frame 2 is missing");
    tick(&mut h, "Quick look");
    tick(&mut h, "Replace frames");
    press(&mut h, "Render frames");
    h.run_steps(2);
    settle(&mut h, "the frames", |a| !a.shell.picture_ui.sequence_busy);
    h.run_steps(4);
    assert!(h.state().shell.picture_ui.sequence_error.is_none());
    assert!(h.state().shell.video.error.is_none());
    assert!(h.query_by_label_contains("Frame 2 is missing").is_none());
    // no gap now: no note, and the button works
    assert!(
        h.query_by_label_contains("Quick look frames have gaps")
            .is_none()
    );
    assert!(!in_window(&h, "Make film").accesskit_node().is_disabled());
    // with a folder that has nothing in it the film command names it
    type_in(&mut h, "Frames folder", "no_such_folder");
    make(&mut h);
    assert!(h.state().shell.video.error.is_some());
    // a message about the folder that was asked goes when another folder is typed
    type_in(&mut h, "Frames folder", "frames_g");
    assert!(h.state().shell.video.error.is_none());
}

#[test]
fn the_film_message_gives_the_length_of_the_film_and_the_time_it_took_apart() {
    let mut shell = Shell::new(vec![]);
    shell.video.last_args = Some(json!({"fps": 10.0}));
    // the length the probe gave
    shell.video_answered(
        "video.encode",
        &json!({"ok": true, "result": {"output": "/p/f.mp4", "bytes": 5, "seconds": 0.4,
            "frames_encoded": 11, "duration": 1.1, "encoder": "libx264"}}),
    );
    assert!((shell.video.length - 1.1).abs() < 1e-9);
    // else the pictures over the rate
    shell.video_answered(
        "video.encode",
        &json!({"ok": true, "result": {"output": "/p/f.mp4", "bytes": 5, "seconds": 0.4,
            "frames_encoded": 11, "encoder": "libx264"}}),
    );
    assert!((shell.video.length - 1.1).abs() < 1e-9);
}

#[test]
fn frames_and_films_are_not_put_in_the_home_folder_by_default() {
    use sf_gui::renderui::default_frames_folder;
    let root = std::env::temp_dir().join(format!("sf-home-{}", std::process::id()));
    let temp = root.join("tmp");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    // no Videos or Pictures: the temporary folder
    let f = default_frames_folder(Some(&home), &temp);
    assert!(f.starts_with(&temp), "{f:?}");
    // Pictures, then Videos when it is there
    std::fs::create_dir_all(home.join("Pictures")).unwrap();
    assert_eq!(
        default_frames_folder(Some(&home), &temp),
        home.join("Pictures").join("Norse ParaCAD")
    );
    std::fs::create_dir_all(home.join("Videos")).unwrap();
    assert_eq!(
        default_frames_folder(Some(&home), &temp),
        home.join("Videos").join("Norse ParaCAD")
    );
    let _ = std::fs::remove_dir_all(&root);
    // and in the window, for a document with no file: never straight in the home folder
    let shell = Shell::new(vec![Doc::new("Part1.sforge", Kind::Part, vec![], vec![])]);
    let folder = std::path::PathBuf::from(shell.frames_folder());
    if let Some(home) = std::env::var_os("HOME") {
        assert_ne!(
            folder.parent(),
            Some(std::path::Path::new(&home)),
            "{folder:?}"
        );
    }
    let film = std::path::PathBuf::from(shell.video_output());
    assert!(film.starts_with(folder.parent().unwrap()), "{film:?}");
}

#[test]
fn a_film_is_not_written_over_unless_replace_film_is_ticked() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    frames(&mut h, "frames_r", false);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    choose(&mut h, "Film encoder", "H.264 (processor)");
    make(&mut h);
    assert!(h.state().shell.video.error.is_none());
    let file = dir.join("frames_r.mp4");
    let first = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(30));
    make(&mut h);
    let e = h.state().shell.video.error.clone().expect("refused");
    assert!(e.contains("already exists") || e.contains("exists"), "{e}");
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), first);
    tick(&mut h, "Replace film");
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    assert!(std::fs::metadata(&file).unwrap().modified().unwrap() > first);
}

#[test]
fn the_automatic_choice_is_the_first_encoder_of_the_list_that_works_and_the_file_is_chosen_by_its_ending()
 {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    frames(&mut h, "frames_x", false);
    let usable_now = h.state().shell.video.usable.clone().unwrap();
    // worked out from the table and from what ffmpeg said, not from the program's answer
    let want = sf_gui::videoui::codec_table("mp4")
        .iter()
        .map(|(c, _, _)| *c)
        .find(|c| usable_now.iter().any(|u| u == c));
    let Some(want) = want else {
        eprintln!("no encoder for mp4 here: skipped");
        return;
    };
    make(&mut h);
    let a = h.state().shell.video.last_args.clone().unwrap();
    assert_eq!(a["codec"], json!(want), "automatic");
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    // a file name typed with another ending is that format: the encoder list follows it
    h.state_mut()
        .shell
        .video_output_picked(&dir.join("other.mkv"));
    h.run_steps(3);
    assert_eq!(
        sf_gui::videoui::FORMATS[h.state().shell.video.format].1,
        "mkv"
    );
    assert!(h.state().shell.video.output.ends_with("other.mkv"));
    // an ending the program does not know gets the ending of the chosen format
    h.state_mut()
        .shell
        .video_output_picked(&dir.join("film.xyz"));
    assert!(
        h.state().shell.video.output.ends_with("film.mkv"),
        "{}",
        h.state().shell.video.output
    );
}

#[test]
fn frames_a_second_outside_1_to_240_is_refused_in_the_window_and_nothing_is_sent() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, _) = window();
    frames(&mut h, "frames_f", false);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    for bad in ["0", "241", "fast", "-5"] {
        type_in(&mut h, "Film frames a second", bad);
        let before = h.state().shell.video.answers;
        press(&mut h, "Make film");
        h.run_steps(4);
        assert_eq!(h.state().shell.video.answers, before, "{bad}: nothing sent");
        let e = h.state().shell.video.error.clone().expect("a message");
        assert!(e.contains("from 1 to 240"), "{bad}: {e}");
    }
    // 1 and 240 are the ends and are fine (the film is made at 1 picture a second: 11 seconds)
    type_in(&mut h, "Film frames a second", "1");
    choose(&mut h, "Film encoder", "H.264 (processor)");
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    assert_eq!(
        h.state().shell.video.last_args.as_ref().unwrap()["fps"],
        json!(1.0)
    );
    let p = probe(&h, "frames_f.mp4");
    assert!((p["duration"].as_f64().unwrap() - 11.0).abs() < 0.5, "{p}");
}

#[test]
fn without_a_working_encoder_or_ffmpeg_the_film_cannot_be_made_and_the_window_says_so() {
    let (mut h, _) = window();
    ribbon(&mut h, "Render");
    settle(&mut h, "ffmpeg's answer", |a| {
        a.shell.video.usable.is_some()
    });
    // as if ffmpeg had said that nothing works here
    h.state_mut().shell.video.usable = Some(Vec::new());
    h.run_steps(3);
    assert!(in_window(&h, "Make film").accesskit_node().is_disabled());
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Film encoder");
    // and as if ffmpeg were not installed: the message and the way out are in the window
    h.state_mut().shell.video.caps_error = Some("ffmpeg is not installed.".into());
    h.state_mut().shell.video.usable = Some(vec!["h264".into()]);
    h.run_steps(3);
    h.get_by_label_contains("ffmpeg is not installed.");
    h.get_by_label_contains("Install ffmpeg to make films.");
    assert!(in_window(&h, "Make film").accesskit_node().is_disabled());
}

// ------------------------------------------------------------------ progress, cancel, size

/// The names of the files that are in the project folder and start with a dot.
fn hidden_files(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let n = e.unwrap().file_name().to_string_lossy().into_owned();
            n.starts_with('.').then_some(n)
        })
        .collect()
}

/// The value of the progress bar of the window (0 to 1), read from the accessibility tree.
fn bar_value(h: &Harness<'static, App>) -> f64 {
    h.get_by_role_and_label(egui::accesskit::Role::ProgressIndicator, "Film progress")
        .accesskit_node()
        .numeric_value()
        .expect("the bar has a value")
}

#[test]
fn the_progress_bar_reaches_100_percent_and_the_temporary_files_are_gone() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    frames(&mut h, "frames_p", false);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    // before a film is made there is no bar, and no Cancel button
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::ProgressIndicator, "Film progress")
            .is_none()
    );
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Cancel film")
            .is_none()
    );
    choose(&mut h, "Film encoder", "H.264 (processor)");
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    // the bar is there with the whole film done: 100 %, and no Cancel button now
    assert_eq!(bar_value(&h), 1.0);
    let p = h.state().shell.video.progress.clone().unwrap();
    assert_eq!((p.percent, p.state.as_str()), (100.0, "done"));
    assert_eq!(sf_gui::videoui::percent_words(p.percent), "100 %");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Cancel film")
            .is_none()
    );
    // the files that carried the progress and the cancel are in the project folder, and gone
    let a = h.state().shell.video.last_args.clone().unwrap();
    for k in ["progress_file", "cancel_file"] {
        let f = PathBuf::from(a[k].as_str().unwrap());
        assert_eq!(f.parent().unwrap(), dir.as_path(), "{k}");
        assert!(
            f.file_name()
                .unwrap()
                .to_string_lossy()
                .contains(&std::process::id().to_string())
        );
        assert!(!f.exists(), "{k} is removed");
    }
    assert_eq!(hidden_files(&dir), Vec::<String>::new());
    // a second film starts from nothing again
    tick(&mut h, "Replace film");
    make(&mut h);
    assert_eq!(bar_value(&h), 1.0);
}

/// `n` small pictures, frame_0001.png ..., in a folder of the project.
fn write_frames(dir: &std::path::Path, folder: &str, n: u32) {
    let f = dir.join(folder);
    std::fs::create_dir_all(&f).unwrap();
    for k in 1..=n {
        let mut rgba = Vec::new();
        for y in 0..48u32 {
            for x in 0..64u32 {
                rgba.extend([
                    ((x * 4 + k) % 256) as u8,
                    ((y * 5 + k * 3) % 256) as u8,
                    ((x ^ y) * 4 % 256) as u8,
                    255,
                ]);
            }
        }
        let png = sf_render::trace::encode_png_rgba(&sf_render::trace::RgbaImage {
            width: 64,
            height: 48,
            rgba,
        })
        .unwrap();
        std::fs::write(f.join(format!("frame_{k:04}.png")), png).unwrap();
    }
}

#[test]
fn a_long_film_is_cancelled_with_the_button_leaves_nothing_and_the_next_film_works() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    ribbon(&mut h, "Render");
    settle(&mut h, "ffmpeg's answer", |a| {
        a.shell.video.usable.is_some()
    });
    // a slow encoder is needed to have time to press the button
    let slow = if usable(&h, "vp9") {
        "VP9 (processor)"
    } else if usable(&h, "av1") {
        "AV1 (processor)"
    } else {
        eprintln!("no slow processor encoder here: skipped");
        return;
    };
    // 600 small pictures made into a 1920 x 1080 film: seconds of work for this encoder
    write_frames(&dir, "slow_frames", 600);
    type_in(&mut h, "Frames folder", "slow_frames");
    choose(&mut h, "Film encoder", slow);
    choose(&mut h, "Film size", "1920 x 1080");
    let before = h.state().shell.video.answers;
    press(&mut h, "Make film");
    h.run_steps(2);
    // while it works: the button says so, Cancel is there, and the bar fills from the file
    assert!(h.state().shell.video.busy);
    in_window(&h, "Cancel film");
    let mut seen = Vec::new();
    let t = Instant::now();
    loop {
        assert!(
            t.elapsed() < Duration::from_secs(120),
            "waited for the first progress"
        );
        assert!(
            h.state().shell.video.answers == before,
            "the film ended before it could be cancelled: {:?} {:?}",
            h.state().shell.video.result,
            h.state().shell.video.error
        );
        std::thread::sleep(Duration::from_millis(30));
        h.step();
        if let Some(p) = &h.state().shell.video.progress {
            if seen.last() != Some(&p.percent) {
                seen.push(p.percent);
            }
            if p.percent > 0.0 {
                break;
            }
        }
    }
    assert!(seen.iter().all(|p| *p < 100.0), "{seen:?}");
    assert!(bar_value(&h) > 0.0 && bar_value(&h) < 1.0);
    let pressed = Instant::now();
    press(&mut h, "Cancel film");
    settle(&mut h, "the answer to the cancel", |a| {
        a.shell.video.answers > before
    });
    h.run_steps(4);
    assert!(
        pressed.elapsed() < Duration::from_secs(8),
        "the cancel took {:?}",
        pressed.elapsed()
    );
    let v = &h.state().shell.video;
    assert!(v.cancelled && !v.busy);
    assert!(v.error.is_none() && v.result.is_none(), "{:?}", v.error);
    h.get_by_label("The film was cancelled.");
    // the button is Make film again, the bar and Cancel are gone, and nothing is left behind
    in_window(&h, "Make film");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::ProgressIndicator, "Film progress")
            .is_none()
    );
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Cancel film")
            .is_none()
    );
    assert!(
        !dir.join("slow_frames.mp4").exists(),
        "the half film is removed"
    );
    assert_eq!(hidden_files(&dir), Vec::<String>::new());
    // the message goes as soon as the next film starts (this one is as slow as the first, so it
    // is still running), and that one is cancelled too
    let again = h.state().shell.video.answers;
    press(&mut h, "Make film");
    h.run_steps(3);
    assert!(
        h.state().shell.video.busy,
        "the second slow film is running"
    );
    assert!(
        h.query_by_label("The film was cancelled.").is_none(),
        "the old message stays while the next film is made"
    );
    press(&mut h, "Cancel film");
    settle(&mut h, "the second cancel", |a| {
        a.shell.video.answers > again
    });
    h.run_steps(3);
    assert!(h.state().shell.video.cancelled);
    assert!(!dir.join("slow_frames.mp4").exists());
    // the next film works: the same pictures at their own size (the name is free again, so
    // Replace film is not needed)
    choose(&mut h, "Film size", "Same as the pictures");
    choose(&mut h, "Film encoder", "H.264 (processor)");
    if !usable(&h, "h264") {
        return;
    }
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    assert!(!h.state().shell.video.cancelled);
    assert!(dir.join("slow_frames.mp4").exists());
    let v = video_stream(&probe(&h, "slow_frames.mp4"));
    assert_eq!(v["frames"].as_f64(), Some(600.0));
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(64), Some(48))
    );
    assert_eq!(bar_value(&h), 1.0);
    assert!(
        h.query_by_label("The film was cancelled.").is_none(),
        "the old message is gone"
    );
}

#[test]
fn a_film_made_larger_keeps_the_shape_of_the_pictures_with_black_bars() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = window();
    frames(&mut h, "frames_s", false);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    choose(&mut h, "Film encoder", "H.264 (processor)");
    choose(&mut h, "Film size", "1280 x 720");
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    let a = h.state().shell.video.last_args.clone().unwrap();
    assert_eq!(
        (&a["width"], &a["height"], &a["pad"], &a["round_size"]),
        (&json!(1280), &json!(720), &json!(true), &json!(true))
    );
    let p = probe(&h, "frames_s.mp4");
    let v = video_stream(&p);
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(1280), Some(720))
    );
    assert_eq!(v["frames"].as_f64(), Some(11.0), "{p}");
    // 640 x 480 (4:3) fitted into 1280 x 720 (16:9): the height 720 gives the width 960, so the
    // picture is columns 160 to 1119 and the bars are columns 0 to 159 and 1120 to 1279
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(dir.join("frames_s.mp4"))
        .args([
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
    assert!(out.status.success());
    assert_eq!(out.stdout.len(), 1280 * 720 * 3);
    let px = |x: usize, y: usize| {
        let i = (y * 1280 + x) * 3;
        let s = &out.stdout[i..i + 3];
        (u32::from(s[0]) + u32::from(s[1]) + u32::from(s[2])) / 3
    };
    for y in [0, 100, 360, 719] {
        for x in [0, 10, 100, 150] {
            assert!(px(x, y) < 12, "left bar ({x}, {y}) is {}", px(x, y));
        }
        for x in [1130, 1200, 1279] {
            assert!(px(x, y) < 12, "right bar ({x}, {y}) is {}", px(x, y));
        }
    }
    // the picture itself is not black at its left and right edge, nor in the middle of the
    // bottom row (the render has a background)
    let lit = |x: usize, y: usize| px(x, y) >= 12;
    assert!(
        lit(175, 360) && lit(1105, 360) && lit(640, 360),
        "{} {} {}",
        px(175, 360),
        px(1105, 360),
        px(640, 360)
    );
    // other sizes: a vertical film of the same pictures has bars above and below
    tick(&mut h, "Replace film");
    choose(&mut h, "Film size", "1080 x 1920 (vertical)");
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    let v = video_stream(&probe(&h, "frames_s.mp4"));
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(1080), Some(1920))
    );
}

#[test]
fn without_a_project_folder_the_progress_and_cancel_files_are_in_the_temporary_folder() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, scratch) = build(false);
    // no project: a folder is named in full
    let folder = scratch.join("frames_t");
    frames(&mut h, folder.to_str().unwrap(), false);
    if !usable(&h, "h264") {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    choose(&mut h, "Film encoder", "H.264 (processor)");
    make(&mut h);
    assert!(
        h.state().shell.video.error.is_none(),
        "{:?}",
        h.state().shell.video.error
    );
    let a = h.state().shell.video.last_args.clone().unwrap();
    for k in ["progress_file", "cancel_file"] {
        let f = PathBuf::from(a[k].as_str().unwrap());
        assert_eq!(f.parent().unwrap(), std::env::temp_dir().as_path(), "{k}");
        assert!(
            f.file_name()
                .unwrap()
                .to_string_lossy()
                .contains(&std::process::id().to_string()),
            "{k}"
        );
        assert!(!f.exists(), "{k} is removed");
    }
    assert_eq!(bar_value(&h), 1.0);
    assert!(scratch.join("frames_t.mp4").exists());
}

#[test]
fn the_answers_to_a_film_set_the_bar_and_the_messages() {
    // the window is not needed: the answers are told to the shell
    let mut shell = Shell::new(vec![]);
    let at = |p: f64| sf_gui::videoui::FilmProgress {
        percent: p,
        frame: 3,
        state: "running".into(),
    };
    // a film that fails: the bar is gone and the words of the error are shown
    shell.video.busy = true;
    shell.video.progress = Some(at(40.0));
    shell.video_answered(
        "video.encode",
        &json!({"ok": false, "error": {"code": "encode_failed", "message": "Broken."}}),
    );
    assert!(!shell.video.busy && shell.video.progress.is_none() && !shell.video.cancelled);
    assert_eq!(shell.video.error.as_deref(), Some("Broken."));
    // a cancelled film: no error, no bar, the flag that gives the message
    shell.video.busy = true;
    shell.video.progress = Some(at(40.0));
    shell.video_answered(
        "video.encode",
        &json!({"ok": false, "error": {"code": "cancelled", "message": "The film was cancelled."}}),
    );
    assert!(shell.video.cancelled && shell.video.progress.is_none());
    assert!(shell.video.error.is_none() && shell.video.result.is_none());
    assert_eq!(shell.status, "Film: cancelled");
    // a film that works: 100 %, the result, and the cancelled flag is gone
    shell.video.busy = true;
    shell.video.progress = Some(at(40.0));
    shell.video_answered(
        "video.encode",
        &json!({"ok": true, "result": {"output": "/p/f.mp4", "bytes": 5, "seconds": 1.0, "frames_encoded": 11, "encoder": "libx264"}}),
    );
    assert!(!shell.video.cancelled && shell.video.error.is_none());
    let p = shell.video.progress.clone().unwrap();
    assert_eq!((p.percent, p.frame), (100.0, 11));
    assert_eq!(shell.video.result.as_ref().unwrap().3, 11);
    assert_eq!(shell.status, "Film: ready");
}

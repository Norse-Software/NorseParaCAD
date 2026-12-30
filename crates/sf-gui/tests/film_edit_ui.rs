#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Film editor window done with the mouse: two tiny clips (a red one and a blue one, made with
//! ffmpeg) are put on the main track by typing their paths and pressing Add clip, joined with a
//! crossfade, checked (the length is worked out here: 1 s + 1 s - 0.5 s = 1.5 s, 15 pictures at 10
//! a second), rendered, and read back with ffprobe and by the colour of pixels at known places.
//! A logo goes in the corner, one clip is made grey, a clip is split. Tests that need ffmpeg say
//! so and stop when it is not installed. (F15.3, wave 7.)

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn have_ffmpeg() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn ffmpeg(args: &[&str]) {
    let o = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// The colour (r, g, b) at the pixel (x, y) of picture number `n` of a film (counting from 0).
fn pixel(film: &Path, n: u32, w: usize, x: usize, y: usize) -> (u8, u8, u8) {
    let o = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(film)
        .args([
            "-vf",
            &format!("select=eq(n\\,{n})"),
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .unwrap();
    let i = (y * w + x) * 3;
    (o.stdout[i], o.stdout[i + 1], o.stdout[i + 2])
}

fn setup() -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-filmedit-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    shell.show_print = false;
    shell.video.fps_text = "10".into();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state_mut().shell.video.edit.open = true;
    h.run_steps(3);
    settle(&mut h, "ffmpeg's answer", |a| {
        a.shell.video.usable.is_some()
    });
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

fn click(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(role, label).click();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    click(h, egui::accesskit::Role::Button, label);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let r = egui::accesskit::Role::TextInput;
    h.get_by_role_and_label(r, label).scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(r, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(r, label).type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    click(h, egui::accesskit::Role::ComboBox, list);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn answers(h: &Harness<'static, App>) -> u64 {
    h.state().shell.video.edit.answers
}

fn wait_answer(h: &mut Harness<'static, App>, before: u64) {
    settle(h, "the answer", |a| a.shell.video.edit.answers > before);
    h.run_steps(4);
}

fn clips(dir: &Path) -> (String, String) {
    let red = dir.join("red.mp4");
    let blue = dir.join("blue.mp4");
    for (c, f) in [("red", &red), ("blue", &blue)] {
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            &format!("color=c={c}:s=128x96:r=10:d=1"),
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            f.to_str().unwrap(),
        ]);
    }
    (red.display().to_string(), blue.display().to_string())
}

fn add_two(h: &mut Harness<'static, App>, red: &str, blue: &str) {
    for p in [red, blue] {
        type_in(h, "New clip file", p);
        press(h, "Add clip");
    }
}

fn libx264(h: &Harness<'static, App>) -> bool {
    h.state()
        .shell
        .video
        .usable
        .as_ref()
        .is_some_and(|u| u.iter().any(|c| c == "h264"))
}

#[test]
fn two_clips_joined_with_a_crossfade_are_checked_rendered_and_read_back() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = setup();
    if !libx264(&h) {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    let (red, blue) = clips(&dir);
    add_two(&mut h, &red, &blue);
    assert_eq!(h.state().shell.video.edit.tracks[0].clips.len(), 2);
    // the second clip joins the first with a crossfade of half a second
    press(&mut h, "Clip 2");
    choose(&mut h, "Transition", "Crossfade");
    // the length is 1 + 1 - 0.5 = 1.5 s, 15 pictures at 10 a second
    let before = answers(&h);
    press(&mut h, "Make");
    press(&mut h, "Check film");
    wait_answer(&mut h, before);
    assert!(
        h.state().shell.video.edit.error.is_none(),
        "{:?}",
        h.state().shell.video.edit.error
    );
    h.get_by_label_contains("The film is 1.5 s long, 15 pictures.");
    // render it to a file of our own
    let out = dir.join("joined.mp4");
    type_in(&mut h, "Edited film file", &out.display().to_string());
    let before = answers(&h);
    press(&mut h, "Render edited film");
    wait_answer(&mut h, before);
    assert!(
        h.state().shell.video.edit.error.is_none(),
        "{:?}",
        h.state().shell.video.edit.error
    );
    h.get_by_label_contains("Film made:");
    let p = call(
        &h,
        "video.probe",
        json!({"path": out.display().to_string(), "count_frames": true}),
    )["result"]
        .clone();
    let s = p["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["type"] == "video" || s["codec_type"] == "video")
        .unwrap()
        .clone();
    assert_eq!(s["frames"].as_f64(), Some(15.0), "{s}");
    assert_eq!(
        s["duration"].as_f64().map(|d| (d * 10.0).round()),
        Some(15.0),
        "{s}"
    );
    // the first picture is red, the last blue
    let (r, g, b) = pixel(&out, 0, 128, 64, 48);
    assert!(r > 200 && g < 70 && b < 70, "first: {r} {g} {b}");
    let (r, g, b) = pixel(&out, 14, 128, 64, 48);
    assert!(b > 200 && r < 70 && g < 70, "last: {r} {g} {b}");
    // half way through the crossfade the two are mixed
    let (r, _, b) = pixel(&out, 7, 128, 64, 48);
    assert!(r > 60 && b > 60, "middle: {r} {b}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_logo_in_the_corner_and_a_grey_clip_are_seen_in_the_pixels() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = setup();
    if !libx264(&h) {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    let (red, _) = clips(&dir);
    let logo = dir.join("logo.png");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=white:s=32x32",
        "-frames:v",
        "1",
        logo.to_str().unwrap(),
    ]);
    type_in(&mut h, "New clip file", &red);
    press(&mut h, "Add clip");
    // the clip is made grey: saturation 0
    type_in(&mut h, "Clip saturation", "0");
    // a logo in the top left corner, a quarter of the film's width (32 of 128 pixels)
    press(&mut h, "Overlays");
    press(&mut h, "Add overlay");
    type_in(&mut h, "Overlay file", &logo.display().to_string());
    choose(&mut h, "Overlay corner", "Top left");
    type_in(&mut h, "Overlay size", "0.25");
    press(&mut h, "Make");
    let out = dir.join("logo.mp4");
    type_in(&mut h, "Edited film file", &out.display().to_string());
    let before = answers(&h);
    press(&mut h, "Render edited film");
    wait_answer(&mut h, before);
    assert!(
        h.state().shell.video.edit.error.is_none(),
        "{:?}",
        h.state().shell.video.edit.error
    );
    // the logo is white where it lies, the rest is grey (red with no colour left: r = g = b)
    let (r, g, b) = pixel(&out, 3, 128, 20, 20);
    assert!(r > 220 && g > 220 && b > 220, "logo: {r} {g} {b}");
    let (r, g, b) = pixel(&out, 3, 128, 100, 70);
    assert!(
        r.abs_diff(g) < 16 && g.abs_diff(b) < 16,
        "grey: {r} {g} {b}"
    );
    assert!(
        r > 20 && r < 200,
        "the grey is neither black nor white: {r}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_clip_is_split_in_two_at_a_time_and_moved() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = setup();
    let (red, blue) = clips(&dir);
    add_two(&mut h, &red, &blue);
    let before = answers(&h);
    type_in(&mut h, "Split time", "0.5");
    press(&mut h, "Split clip");
    wait_answer(&mut h, before);
    let e = &h.state().shell.video.edit;
    assert!(e.error.is_none(), "{:?}", e.error);
    // red [0, 0.5], red [0.5, 1], blue
    assert_eq!(e.tracks[0].clips.len(), 3);
    assert_eq!(e.tracks[0].clips[0].trim_end, "0.5");
    assert_eq!(e.tracks[0].clips[1].trim_start, "0.5");
    assert!(e.tracks[0].clips[2].path.ends_with("blue.mp4"));
    // the last clip is moved one place earlier and the order follows
    press(&mut h, "Clip 3");
    press(&mut h, "Move clip earlier");
    let e = &h.state().shell.video.edit;
    assert!(e.tracks[0].clips[1].path.ends_with("blue.mp4"));
    assert_eq!(e.sel_clip, 1);
    press(&mut h, "Remove clip");
    assert_eq!(h.state().shell.video.edit.tracks[0].clips.len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_bad_number_and_an_empty_film_say_what_is_wrong_and_the_render_window_opens_the_editor() {
    let (mut h, dir) = setup();
    // nothing on the main track
    let before = answers(&h);
    press(&mut h, "Make");
    press(&mut h, "Check film");
    assert_eq!(answers(&h), before, "nothing was sent");
    h.get_by_label_contains("The main track has no clip");
    // a clip with a trim that is not a number
    press(&mut h, "Clips");
    type_in(&mut h, "New clip file", "a.mp4");
    press(&mut h, "Add clip");
    type_in(&mut h, "Trim start", "soon");
    press(&mut h, "Make");
    press(&mut h, "Check film");
    h.get_by_label_contains("Trim start must be a number.");
    // the Render window has the button that opens the editor
    h.state_mut().shell.video.edit.open = false;
    h.state_mut().shell.picture_ui.open = true;
    h.run_steps(4);
    press(&mut h, "Edit film");
    assert!(h.state().shell.video.edit.open);
    let _ = std::fs::remove_dir_all(dir);
}

/// How many pixels of picture `n` in the rectangle (x0..x1, y0..y1) satisfy `f`.
fn count(
    film: &Path,
    n: u32,
    w: usize,
    rect: (usize, usize, usize, usize),
    f: impl Fn(u8, u8, u8) -> bool,
) -> usize {
    let o = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(film)
        .args([
            "-vf",
            &format!("select=eq(n\\,{n})"),
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .unwrap();
    let mut c = 0;
    for y in rect.1..rect.3 {
        for x in rect.0..rect.2 {
            let i = (y * w + x) * 3;
            if f(o.stdout[i], o.stdout[i + 1], o.stdout[i + 2]) {
                c += 1;
            }
        }
    }
    c
}

#[test]
fn a_text_band_a_watermark_and_subtitles_are_drawn_on_the_film() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = setup();
    if !libx264(&h) {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    let (red, _) = clips(&dir);
    type_in(&mut h, "New clip file", &red);
    press(&mut h, "Add clip");
    press(&mut h, "Overlays");
    // a text band at the top
    choose(&mut h, "New overlay kind", "Text band");
    press(&mut h, "Add overlay");
    type_in(&mut h, "Overlay text", "BAND");
    click(
        &mut h,
        egui::accesskit::Role::CheckBox,
        "Band at the bottom",
    );
    // a watermark word in the centre
    choose(&mut h, "New overlay kind", "Watermark");
    press(&mut h, "Add overlay");
    type_in(&mut h, "Overlay text", "WM");
    choose(&mut h, "Overlay corner", "Centre");
    type_in(&mut h, "Overlay opacity", "1");
    // a subtitle that shows for the first half second only
    choose(&mut h, "New overlay kind", "Subtitles");
    press(&mut h, "Add overlay");
    type_in(&mut h, "Subtitle lines", "0 0.5 Hello");
    press(&mut h, "Make");
    let out = dir.join("overlays.mp4");
    type_in(&mut h, "Edited film file", &out.display().to_string());
    let before = answers(&h);
    press(&mut h, "Render edited film");
    wait_answer(&mut h, before);
    let err = h.state().shell.video.edit.error.clone();
    if err
        .as_deref()
        .is_some_and(|e| e.to_lowercase().contains("font"))
    {
        eprintln!("no font for drawtext here: skipped ({err:?})");
        return;
    }
    assert!(err.is_none(), "{err:?}");
    // the band is black at the top where the film is red
    let (r, g, b) = pixel(&out, 3, 128, 3, 3);
    assert!(r < 40 && g < 40 && b < 40, "band: {r} {g} {b}");
    // the watermark word is white in the middle: some pixels have lost the red
    let wm = count(&out, 3, 128, (30, 30, 98, 66), |_, g, _| g > 40);
    assert!(wm > 3, "watermark pixels: {wm}");
    // (the red film has no green anywhere: the same area at the end, with no overlay, is clear)
    // the subtitle is white near the bottom at 0.2 s (picture 2) and gone at 0.8 s (picture 8)
    // (a pixel that is no longer plain red: the dark box behind the words, or the words)
    let early = count(&out, 2, 128, (0, 66, 128, 96), |r, g, _| r < 200 || g > 100);
    let late = count(&out, 8, 128, (0, 66, 128, 96), |r, g, _| r < 200 || g > 100);
    assert!(early > 30, "subtitle pixels at 0.2 s: {early}");
    assert_eq!(late, 0, "no subtitle at 0.8 s");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sound_file_is_mixed_in_and_a_layer_lies_in_the_corner() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = setup();
    if !libx264(&h) {
        eprintln!("libx264 is not usable here: skipped");
        return;
    }
    let (red, blue) = clips(&dir);
    let tone = dir.join("tone.wav");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=3",
        tone.to_str().unwrap(),
    ]);
    type_in(&mut h, "New clip file", &red);
    press(&mut h, "Add clip");
    // a layer with the blue clip, half the width, in the bottom right corner
    press(&mut h, "Add track");
    type_in(&mut h, "New clip file", &blue);
    press(&mut h, "Add clip");
    choose(&mut h, "Track corner", "Bottom right");
    type_in(&mut h, "Track size", "0.5");
    // the sound
    press(&mut h, "Sound and colour");
    type_in(&mut h, "New sound file", &tone.display().to_string());
    press(&mut h, "Add sound");
    type_in(&mut h, "Sound volume", "0.5");
    press(&mut h, "Make");
    let out = dir.join("mixed.mp4");
    type_in(&mut h, "Edited film file", &out.display().to_string());
    let before = answers(&h);
    press(&mut h, "Render edited film");
    wait_answer(&mut h, before);
    assert!(
        h.state().shell.video.edit.error.is_none(),
        "{:?}",
        h.state().shell.video.edit.error
    );
    // the red film (1 s) has the blue layer in its lower right quarter and red in the upper left
    let (r, g, b) = pixel(&out, 3, 128, 100, 80);
    assert!(b > 200 && r < 70 && g < 70, "layer: {r} {g} {b}");
    let (r, g, b) = pixel(&out, 3, 128, 20, 20);
    assert!(r > 200 && g < 70 && b < 70, "film: {r} {g} {b}");
    // a sound track as long as the film (the 3 s tone is cut to 1 s)
    let p = call(
        &h,
        "video.probe",
        json!({"path": out.display().to_string()}),
    )["result"]
        .clone();
    let a = p["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["type"] == "audio" || s["codec_type"] == "audio")
        .unwrap_or_else(|| panic!("an audio stream in {p}"))
        .clone();
    let d = a["duration"]
        .as_f64()
        .unwrap_or(p["duration"].as_f64().unwrap_or(0.0));
    assert!((d - 1.0).abs() < 0.15, "audio {d} s");
    let _ = std::fs::remove_dir_all(dir);
}

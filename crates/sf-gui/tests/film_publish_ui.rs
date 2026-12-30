#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Publish window done with the mouse: a preset is chosen and put in the Render window; a
//! thumbnail with a title is made from a picture file (its size, a corner pixel and the lit letters
//! are read back from the PNG); the description with chapters is written beside the film. The
//! picture is made with ffmpeg: tests say so and stop when it is not installed. (F15.3, wave 7.)

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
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

fn setup() -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-filmpub-{}-{n}", std::process::id()));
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
    shell.video.usable = Some(vec!["h264".into(), "hevc".into()]);
    shell.video.asked_caps = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state_mut().shell.video.publish.film = project.join("film.mp4").display().to_string();
    h.state_mut().shell.video.publish.open = true;
    h.run_steps(3);
    settle(&mut h, "the presets", |a| {
        !a.shell.video.publish.presets.is_empty()
    });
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

fn wait_answers(h: &mut Harness<'static, App>, before: u64) {
    settle(h, "the answer", |a| a.shell.video.publish.answers > before);
    h.run_steps(4);
}

fn decode(path: &Path) -> (u32, u32, Vec<u8>, png::ColorType) {
    let mut r = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    (info.width, info.height, buf, info.color_type)
}

#[test]
fn a_preset_is_chosen_kept_and_put_in_the_render_window() {
    let (mut h, dir) = setup();
    // the presets of the command are on offer
    let labels: Vec<String> = h
        .state()
        .shell
        .video
        .publish
        .presets
        .iter()
        .map(|p| p.1.clone())
        .collect();
    assert!(labels.len() >= 9, "{labels:?}");
    let tall = labels
        .iter()
        .find(|l| l.contains("1080x1920") || l.to_lowercase().contains("vertical"))
        .expect("a vertical preset")
        .clone();
    choose(&mut h, "Publish preset", &tall);
    let before = h.state().shell.video.publish.answers;
    press(&mut h, "Keep for this film");
    wait_answers(&mut h, before);
    assert!(
        h.state().shell.video.publish.error.is_none(),
        "{:?}",
        h.state().shell.video.publish.error
    );
    press(&mut h, "Use in Render window");
    let v = &h.state().shell.video;
    assert_eq!(v.size, sf_gui::filmpresets::size_index(Some((1080, 1920))));
    assert_eq!(v.fps_text, "30");
    // the file beside the film remembers it
    let side = std::fs::read_to_string(dir.join("film.publish.json")).unwrap();
    assert!(side.contains("1920"), "{side}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_thumbnail_with_a_title_is_made_from_a_picture_and_the_description_with_chapters() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = setup();
    let src = dir.join("still.png");
    let o = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x2040c0:s=320x180",
            "-frames:v",
            "1",
        ])
        .arg(&src)
        .output()
        .unwrap();
    assert!(o.status.success());
    choose(&mut h, "Thumbnail source", "Picture file");
    type_in(&mut h, "Thumbnail source path", &src.display().to_string());
    type_in(&mut h, "Thumbnail title", "HELLO");
    type_in(&mut h, "Thumbnail width", "640");
    type_in(&mut h, "Thumbnail height", "360");
    let out = dir.join("thumb.png");
    type_in(&mut h, "Thumbnail file", &out.display().to_string());
    let before = h.state().shell.video.publish.answers;
    press(&mut h, "Make thumbnail");
    wait_answers(&mut h, before);
    assert!(
        h.state().shell.video.publish.error.is_none(),
        "{:?}",
        h.state().shell.video.publish.error
    );
    h.get_by_label_contains("Thumbnail made:");
    assert!(
        h.state().shell.video.publish.texture.is_some(),
        "the picture is shown"
    );
    let (w, hh, px, ct) = decode(&out);
    assert_eq!((w, hh), (640, 360));
    let n = match ct {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        other => panic!("{other:?}"),
    };
    // a corner far from the text has the colour of the source
    let (r, g, b) = (px[0], px[1], px[2]);
    assert!(
        r.abs_diff(0x20) < 6 && g.abs_diff(0x40) < 6 && b.abs_diff(0xc0) < 6,
        "{r} {g} {b}"
    );
    // the letters are lit: white (or a plate) in the lower third
    let lit = (240 * 640..360 * 640)
        .filter(|i| px[i * n] > 235 && px[i * n + 1] > 235 && px[i * n + 2] > 235)
        .count();
    assert!(lit > 150, "{lit} white pixels");
    // the description, with chapters, is written beside the film
    type_in(&mut h, "Description summary", "A box that grows.");
    type_in(
        &mut h,
        "Description chapters",
        "0:00 Start\n0:10 Middle\n0:20 End",
    );
    let before = h.state().shell.video.publish.answers;
    press(&mut h, "Make description");
    wait_answers(&mut h, before);
    assert!(
        h.state().shell.video.publish.error.is_none(),
        "{:?}",
        h.state().shell.video.publish.error
    );
    let text = h
        .state()
        .shell
        .video
        .publish
        .description
        .clone()
        .expect("a description");
    assert!(
        text.contains("0:10 Middle") && text.contains("A box that grows."),
        "{text}"
    );
    let file = std::fs::read_to_string(dir.join("film.description.txt")).unwrap();
    assert_eq!(file, text);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_chapter_line_without_a_title_is_refused_and_nothing_is_sent() {
    let (mut h, dir) = setup();
    type_in(&mut h, "Description chapters", "0:00");
    let before = h.state().shell.video.publish.answers;
    press(&mut h, "Make description");
    assert_eq!(h.state().shell.video.publish.answers, before);
    h.get_by_label_contains("Chapter line 1: write the time, then the title.");
    assert_eq!(
        sf_gui::filmpublish::chapter_lines("0:00 Start\n75 Motor").unwrap(),
        vec![
            serde_json::json!({"start": "0:00", "title": "Start"}),
            serde_json::json!({"start": 75.0, "title": "Motor"})
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_thumbnail_from_a_frames_folder_takes_the_busiest_picture() {
    if !have_ffmpeg() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let (mut h, dir) = setup();
    let frames = dir.join("frames");
    std::fs::create_dir_all(&frames).unwrap();
    // pictures 1 and 3 are one flat colour, picture 2 is a test pattern: the busiest is 2
    for (n, src) in [
        (1, "color=c=gray:s=160x90"),
        (2, "testsrc=s=160x90"),
        (3, "color=c=gray:s=160x90"),
    ] {
        let o = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                src,
                "-frames:v",
                "1",
            ])
            .arg(frames.join(format!("frame_{n:04}.png")))
            .output()
            .unwrap();
        assert!(o.status.success());
    }
    type_in(
        &mut h,
        "Thumbnail source path",
        &frames.display().to_string(),
    );
    let out = dir.join("busy.png");
    type_in(&mut h, "Thumbnail file", &out.display().to_string());
    let before = h.state().shell.video.publish.answers;
    press(&mut h, "Make thumbnail");
    wait_answers(&mut h, before);
    assert!(
        h.state().shell.video.publish.error.is_none(),
        "{:?}",
        h.state().shell.video.publish.error
    );
    let r = h.state().shell.video.publish.thumb_result.clone().unwrap();
    assert_eq!(r["frame"], serde_json::json!(2), "{r}");
    assert!(out.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The film presets of the Render window, done with the mouse: a ready-made preset fills in the
//! format, the quality, the size and the frames a second; an own preset is saved under a name,
//! kept in a file beside the settings, found again by a new window, and deleted. The graphics
//! card is faked through the list of usable encoders (no ffmpeg is run).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::filmpresets as fp;
use sf_gui::shell::Shell;

static N: AtomicUsize = AtomicUsize::new(0);

fn folder() -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-presets-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn window(dir: &std::path::Path, gpu: bool) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.settings_path = Some(dir.join("settings.json"));
    shell.show_print = false;
    let mut usable: Vec<String> = ["h264", "hevc", "vp9", "av1"].map(String::from).to_vec();
    if gpu {
        usable.push("h264_nvenc".into());
    }
    shell.video.usable = Some(usable);
    shell.video.asked_caps = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    h.state_mut().shell.picture_ui.open = true;
    h.run_steps(4);
    h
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

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_name(h: &mut Harness<'static, App>, text: &str) {
    let l = "Film preset name";
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, l)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, l)
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, l)
        .type_text(text);
    h.run_steps(3);
}

#[test]
fn a_ready_preset_fills_in_the_film_choices() {
    let dir = folder();
    let mut h = window(&dir, false);
    choose(&mut h, "Film preset", "Vertical short");
    let v = &h.state().shell.video;
    assert_eq!(v.format, 0, "MP4");
    assert_eq!(v.size, fp::size_index(Some((1080, 1920))));
    assert_eq!(v.quality, 1);
    assert_eq!(v.fps_text, "30");
    assert_eq!(v.preset.as_deref(), Some("Vertical short"));
    choose(&mut h, "Film preset", "Small GIF");
    let v = &h.state().shell.video;
    assert_eq!(sf_gui::videoui::FORMATS[v.format].1, "gif");
    assert_eq!(v.size, fp::size_index(Some((854, 480))));
    assert_eq!(v.fps_text, "15");
    // changing a choice by hand ends the preset
    choose(&mut h, "Film size", "1280 x 720");
    h.run_steps(2);
    assert_eq!(h.state().shell.video.preset, None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_graphics_card_preset_uses_the_card_when_it_works_and_the_processor_when_not() {
    let dir = folder();
    let mut h = window(&dir, true);
    choose(&mut h, "Film preset", "Fast, graphics card");
    let s = &h.state().shell;
    let choices = s.video_choices();
    let picked = choices[s.video.encoder - 1].0;
    assert_eq!(picked, "h264_nvenc");
    let mut h2 = window(&dir, false);
    choose(&mut h2, "Film preset", "Fast, graphics card");
    assert_eq!(
        h2.state().shell.video.encoder,
        0,
        "automatic: the processor"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_own_preset_is_saved_kept_in_a_file_found_again_and_deleted() {
    let dir = folder();
    let mut h = window(&dir, false);
    choose(&mut h, "Film size", "854 x 480");
    choose(&mut h, "Film quality", "High");
    type_name(&mut h, "My draft");
    press(&mut h, "Save film preset");
    assert_eq!(h.state().shell.video.preset.as_deref(), Some("My draft"));
    let file = dir.join(fp::PRESETS_FILE);
    let saved = fp::load(&file);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "My draft");
    assert_eq!(saved[0].size, Some((854, 480)));
    assert_eq!(saved[0].crf, 18);
    // a new window reads it, and choosing it sets the choices again
    let mut h2 = window(&dir, false);
    choose(&mut h2, "Film preset", "Small GIF");
    choose(&mut h2, "Film preset", "My draft");
    let v = &h2.state().shell.video;
    assert_eq!(v.size, fp::size_index(Some((854, 480))));
    assert_eq!(v.quality, 2);
    assert_eq!(sf_gui::videoui::FORMATS[v.format].1, "mp4");
    // delete it
    press(&mut h2, "Delete film preset");
    assert!(fp::load(&file).is_empty());
    assert_eq!(h2.state().shell.video.preset, None);
    // a ready-made preset cannot be deleted: the button is grey
    choose(&mut h2, "Film preset", "Web 1080p");
    let b = h2.get_by_role_and_label(egui::accesskit::Role::Button, "Delete film preset");
    assert!(b.accesskit_node().is_disabled());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_name_of_a_ready_preset_is_refused() {
    let dir = folder();
    let mut h = window(&dir, false);
    type_name(&mut h, "web 1080p");
    press(&mut h, "Save film preset");
    assert!(fp::load(&dir.join(fp::PRESETS_FILE)).is_empty());
    h.get_by_label_contains("comes with the program");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn presets_survive_a_damaged_file_and_json_round_trip() {
    let dir = folder();
    let f = dir.join(fp::PRESETS_FILE);
    std::fs::write(&f, "{ not json").unwrap();
    assert!(fp::load(&f).is_empty());
    let p = fp::Preset {
        name: "A".into(),
        format: "webm".into(),
        prefer: fp::Prefer::Processor,
        crf: 28,
        size: Some((1280, 720)),
        fps: Some(24.0),
    };
    fp::save(&f, std::slice::from_ref(&p));
    assert_eq!(fp::load(&f), vec![p]);
    // an unknown size and a bad format are dropped, not guessed
    assert!(fp::Preset::from_json(&serde_json::json!({"name": "x", "format": "avi"})).is_none());
    let q =
        fp::Preset::from_json(&serde_json::json!({"name": "x", "format": "mp4", "size": [3, 4]}))
            .unwrap();
    assert_eq!(q.size, None);
    let _ = std::fs::remove_dir_all(dir);
}

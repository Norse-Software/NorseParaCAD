#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pictures of the start screen and the About window, drawn on the processor
//! (`crisp_common::CpuRenderer`), in every look (`Look::ALL`), dark and light, both layouts
//! and two window sizes, to be looked at by eye. Only written when `SF_HOME_SHOTS` names a folder;
//! the test does nothing otherwise.
mod crisp_common;

use crisp_common::CpuRenderer;
use eframe::egui;
use egui_kittest::Harness;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;
use sf_gui::theme::{Layout, Look};

fn window(
    look: Look,
    dark: bool,
    layout: Layout,
    size: egui::Vec2,
    recent: &[String],
    about: bool,
) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    // a session, so that the buttons are as a person sees them (not grey)
    shell.live = Some(sf_gui::live::Live::start(
        None,
        None,
        sf_mcp::gate::WriteLevel::AskAlways,
        false,
    ));
    shell.look = look;
    shell.dark = dark;
    shell.layout = layout;
    shell.home = true;
    shell.about_open = about;
    for f in recent {
        shell.remember_file(f);
    }
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .renderer(CpuRenderer::default())
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    let t = std::time::Instant::now();
    while h.state().shell.docs[0].id.is_none() && t.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(15));
        h.step();
    }
    h.state_mut().shell.home = true;
    h.run_steps(8);
    h
}

#[test]
fn pictures_of_home_and_about_when_asked_for() {
    let Some(dir) = std::env::var_os("SF_HOME_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let files = dir.join("files");
    std::fs::create_dir_all(&files).unwrap();
    let recent: Vec<String> = ["bracket.sforge", "gearbox.sforge", "lid.sforge"]
        .iter()
        .map(|n| {
            let f = files.join(n);
            std::fs::write(&f, "x").unwrap();
            f.display().to_string()
        })
        .collect();
    let only = std::env::var("SF_HOME_ONLY").unwrap_or_default();
    for (look, ln) in Look::ALL.map(|l| (l, l.key())) {
        for (dark, dn) in [(true, "dark"), (false, "light")] {
            for (layout, lay) in [(Layout::Classic, "classic"), (Layout::Floating, "floating")] {
                for (size, sn) in [
                    (egui::vec2(1600.0, 900.0), "1600"),
                    (egui::vec2(1280.0, 720.0), "1280"),
                ] {
                    for (with, wn) in [(false, "empty"), (true, "recent")] {
                        let name = format!("{ln}-{dn}-{lay}-{sn}-{wn}");
                        if !name.contains(&only) {
                            continue;
                        }
                        let r: &[String] = if with { &recent } else { &[] };
                        let mut h = window(look, dark, layout, size, r, false);
                        h.render()
                            .unwrap()
                            .save(dir.join(format!("{name}.png")))
                            .unwrap();
                    }
                }
            }
            let name = format!("{ln}-{dn}-classic-about");
            if name.contains(&only) {
                let mut h = window(
                    look,
                    dark,
                    Layout::Classic,
                    egui::vec2(1600.0, 900.0),
                    &[],
                    true,
                );
                h.render()
                    .unwrap()
                    .save(dir.join(format!("{name}.png")))
                    .unwrap();
            }
        }
    }
}

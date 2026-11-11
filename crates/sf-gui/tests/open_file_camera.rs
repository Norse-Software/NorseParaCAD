#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A document opened from a file starts with the whole part in the picture, not a close-up: the
//! camera is framed by the program (the test never sets it), drawn on the software Vulkan device.
//! One test in this file: two software devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(2);
}

/// The box round what is drawn, as pixel numbers (min x, min y, max x, max y), with the size.
fn seen(h: &mut Harness<'static, App>, i: usize) -> (Option<[u32; 4]>, (u32, u32)) {
    let bg = h.state().shell.view_background();
    let (w, hh, px) = h
        .state_mut()
        .shell
        .view_rgba(i)
        .expect("the view is on the card");
    let mut bbox: Option<[u32; 4]> = None;
    for y in 0..hh {
        for x in 0..w {
            let k = ((y * w + x) * 4) as usize;
            let d = (0..3)
                .map(|c| (i32::from(px[k + c]) - i32::from(bg[c])).abs())
                .max()
                .unwrap();
            if d > 6 {
                bbox = Some(match bbox {
                    None => [x, y, x, y],
                    Some([a, b, c, e]) => [a.min(x), b.min(y), c.max(x), e.max(y)],
                });
            }
        }
    }
    (bbox, (w, hh))
}

#[test]
fn a_document_opened_from_a_file_shows_the_whole_part() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-open-camera-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    // a file made by an agent on a session of its own
    let path = project.join("Big.sforge");
    {
        let host = sf_mcp::start_session(Some(project.clone()));
        let run = |name: &str, args: Value| {
            let r = host.call_as("agent", name, args);
            assert_eq!(r["ok"], json!(true), "{name}: {r}");
        };
        run("part.new", json!({}));
        run(
            "feature.add_sheet_base",
            json!({"points": [[-30.0, -20.0], [30.0, -20.0], [30.0, 20.0], [-30.0, 20.0]], "thickness": 2, "radius": 2, "material": "steel"}),
        );
        run(
            "feature.add_flange",
            json!({"edge": {"index": 0}, "length": 120}),
        );
        run("document.save", json!({"path": path.to_str()}));
        // an assembly of two parts, saved too
        for (name, size) in [("plate", [300, 200, 20]), ("post", [20, 20, 400])] {
            let r = host.call_as("agent", "part.new", json!({}));
            let d = r["result"]["doc"].clone();
            run(
                "feature.add_primitive",
                json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
            );
            let f = project.join(format!("{name}.sforge"));
            run("document.save", json!({"doc": d, "path": f.to_str()}));
        }
        let r = host.call_as("agent", "assembly.new", json!({}));
        let d = r["result"]["doc"].clone();
        for name in ["plate", "post"] {
            let f = project.join(format!("{name}.sforge"));
            run("assembly.place", json!({"doc": d, "path": f.to_str()}));
        }
        run(
            "document.save",
            json!({"doc": d, "path": project.join("Asm.sforge").to_str()}),
        );
    }
    // the program as it starts: the Home tab, nothing open, a blank document that is not shown
    let mut d = Doc::new("", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start_blank(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
    ));
    shell.home = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    // opened as a person opens it from the list of the last used
    h.state_mut().shell.open_path(path.to_str().unwrap());
    settle(&mut h, "the opened part", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.path.is_some() && !d.bodies.is_empty())
    });
    let i = h.state().shell.active;
    check(&mut h, i, "the part");
    let asm = project.join("Asm.sforge");
    h.state_mut().shell.open_path(asm.to_str().unwrap());
    settle(&mut h, "the opened assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && !d.bodies.is_empty())
    });
    let i = h.state().shell.active;
    h.run_steps(10);
    check(&mut h, i, "the assembly");
}

fn check(h: &mut Harness<'static, App>, i: usize, what: &str) {
    h.run_steps(10);
    let (bbox, (w, hh)) = seen(h, i);
    let [x0, y0, x1, y1] = bbox.expect("something is drawn");
    // the box is the whole picture's business: inside it, and not a speck
    assert!(
        x0 > 2 && y0 > 2 && x1 < w - 3 && y1 < hh - 3,
        "{what} runs off the view: {bbox:?} in {w} x {hh}"
    );
    assert!(
        (x1 - x0) * 2 > w || (y1 - y0) * 2 > hh,
        "{what} is a speck: {bbox:?} in {w} x {hh}"
    );
}

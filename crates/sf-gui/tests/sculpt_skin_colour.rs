#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sculpted part in the 3D view has the colour the Render window gives it. The blue seen
//! on a sculpt-only part was not a sculpt-mode tint: the skin of a sculpt that is a body of its
//! own was given the second colour of the palette (blue) at every moment, in every mode, while
//! the picture uses the part's own look (the first colour, gold, unless the part was given
//! another). Now the skin is drawn as a solid body would be.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-skin-colour-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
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

#[test]
fn a_sculpt_only_part_is_drawn_in_the_colour_of_a_body_and_the_part_s_look() {
    let mut h = window();
    let r = call(
        &h,
        "sculpt.create",
        json!({"name": "block", "shape": "box", "width": 60, "depth": 40, "height": 30, "resolution": 12}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the sculpt in the view", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    // no look given: the colour the Render window uses, the first of the palette (gold), not blue
    assert_eq!(
        h.state().shell.docs[0].bodies[0].colour,
        sf_bridge::PALETTE[0]
    );
    // a look given to the part is the colour of the skin too
    call(&h, "part.set_appearance", json!({"appearance": "Copper"}));
    let want = sf_core::materials::colour_of("", "Copper").expect("Copper has a colour");
    settle(&mut h, "the look", |a| {
        a.shell.docs[0].bodies[0].colour == want
    });
    h.run_steps(3);
    // leaving the sculpt tab changes nothing
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    assert_eq!(h.state().shell.docs[0].bodies[0].colour, want);
}

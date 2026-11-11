#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Mould Split preview on a shelled lid, really drawn (the window gets a drawing device on
//! the processor, the software Vulkan the other viewport tests use, so the 3D view is drawn
//! exactly as in the program). The lid is the one of the real-window run: a tapered, rounded box
//! shelled open at the bottom, with a work plane at the parting face, and it was looked at in the
//! Print tab first. That is what left the view empty in the real window: "Show on plate" kept
//! drawing the lid where it stands on the print plate after the tab was left, and the preview
//! came back in a second, but at the place the part is modelled, out of the picture framed on
//! the plate. Since 10 Nov 2026 the plate is drawn only while the Print tab is in front: back in
//! Design the lid is drawn where it is modelled and the view is framed on it again.
//!
//! Here: back in Design the lid is where it is modelled and in the picture; while the session is
//! held busy the part stays in the picture; the preview comes back (waited for on the dialog's
//! own state, never on time) with the part, a see-through cavity half and a solid core half, all
//! in the frame of the picture and round the part; and the top of the lid shows through the
//! cavity half.
//!
//! One test in this file: two software devices in one process can crash.

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind, MOULD_CAVITY_COLOUR, MOULD_CORE_COLOUR};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Body;

type Bounds = ([f64; 3], [f64; 3]);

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
    r["result"].clone()
}

struct Card {
    w: u32,
    h: u32,
    px: Vec<u8>,
    bg: [u8; 3],
}

impl Card {
    fn read(h: &mut Harness<'static, App>) -> Card {
        let bg = h.state().shell.view_background();
        let (w, hh, px) = h
            .state_mut()
            .shell
            .view_rgba(0)
            .expect("the view is on the card");
        Card { w, h: hh, px, bg }
    }

    fn at(&self, x: f64, y: f64) -> [u8; 3] {
        let (x, y) = (x.round() as i64, y.round() as i64);
        assert!(
            x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h,
            "pixel ({x}, {y}) is outside the {} x {} view",
            self.w,
            self.h
        );
        let k = (y as u32 * self.w + x as u32) as usize * 4;
        [self.px[k], self.px[k + 1], self.px[k + 2]]
    }

    fn is_bg(&self, p: [u8; 3]) -> bool {
        (0..3).all(|c| (i32::from(p[c]) - i32::from(self.bg[c])).abs() <= 6)
    }

    fn drawn(&self) -> usize {
        self.px
            .chunks(4)
            .filter(|p| !self.is_bg([p[0], p[1], p[2]]))
            .count()
    }

    /// Write the picture as a PPM for a look (when `SF_DUMP_CARD` names the folder).
    fn dump(&self, name: &str) {
        if let Some(dir) = std::env::var_os("SF_DUMP_CARD") {
            let mut out = format!("P6\n{} {}\n255\n", self.w, self.h).into_bytes();
            for p in self.px.chunks(4) {
                out.extend([p[0], p[1], p[2]]);
            }
            std::fs::write(std::path::Path::new(&dir).join(name), out).unwrap();
        }
    }
}

fn bounds(b: &Body) -> Bounds {
    sf_viewport::bounds_of(std::slice::from_ref(b)).expect("the body has triangles")
}

fn named<'a>(bodies: &'a [Body], name: &str) -> &'a Body {
    bodies
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no body {name}"))
}

fn same(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|k| (a.0[k] - b.0[k]).abs() < 1e-6 && (a.1[k] - b.1[k]).abs() < 1e-6)
}

#[test]
fn the_mould_preview_of_a_lid_looked_at_on_the_print_plate_is_drawn_round_the_part_with_a_see_through_cavity()
 {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let mut d = Doc::new("Lid.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 1400.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());

    // the lid of the real-window run (its file's history, step by step)
    let sk = call(
        &h,
        "sketch.new",
        json!({"plane": "XY", "name": "Lid sketch"}),
    )["sketch"]
        .clone();
    call(
        &h,
        "sketch.add_rectangle_center",
        json!({"sketch": sk, "center": [0, 0], "corner": [45, 30]}),
    );
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 18, "taper": -2, "name": "Lid"}),
    );
    call(
        &h,
        "feature.add_fillet",
        json!({"radius": 8, "edges": [{"where": {"direction": "z", "angle_deg": 10}}], "name": "Corner rounds"}),
    );
    call(
        &h,
        "feature.add_shell",
        json!({"thickness": 2, "faces": [{"near": [0, 0, 0]}], "name": "Shell"}),
    );
    call(
        &h,
        "feature.add_workplane",
        json!({"name": "Parting", "base": "XY", "offset": 0}),
    );
    settle(&mut h, "the lid", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "workplane")
            && a.shell.docs[0].bodies.len() == 1
    });
    h.run_steps(5);

    // looked at in the Print tab ("Show on plate" is on by default): the lid is drawn where it
    // stands on the plate, away from where it is modelled
    let modelled = bounds(named(&h.state().shell.docs[0].bodies, "Solid1"));
    h.state_mut().shell.show_print = true;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    h.run_steps(5);
    let on_plate = bounds(named(&h.state().shell.docs[0].bodies, "Solid1"));
    assert!(
        on_plate.0[0] > modelled.1[0],
        "the lid is drawn on the plate, away from where it is modelled: {on_plate:?}, {modelled:?}"
    );
    // then back to Design (a click on its tab): the lid is drawn where it is modelled again
    h.get_by_label("Design").click();
    h.run_steps(10);
    assert!(
        !h.state().shell.docs[0].on_plate(),
        "the plate is the Print tab's"
    );
    let shown_part = bounds(named(&h.state().shell.docs[0].bodies, "Solid1"));
    assert!(
        same(shown_part, modelled),
        "the lid is drawn where it is modelled: {shown_part:?}, {modelled:?}"
    );
    let card = Card::read(&mut h);
    card.dump("lid-before.ppm");
    let before = card.drawn();
    assert!(before > 10_000, "the lid is in the picture: {before}");

    // the session is busy: the try waits, and the picture keeps the lid all the while
    let (release, held) = channel::<()>();
    let host = h.state().shell.live.as_ref().unwrap().host.clone();
    let busy = std::thread::spawn(move || {
        host.run(move |_, _| {
            let _ = held.recv();
        })
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Mould Split")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.dialog.as_ref().unwrap().inflight);
    let card = Card::read(&mut h);
    card.dump("lid-waiting.ppm");
    assert!(
        card.drawn() > before / 2,
        "the lid stays in the picture while the try is out: {} against {before}",
        card.drawn()
    );
    release.send(()).unwrap();
    busy.join().unwrap();

    // the preview: waited for on the dialog itself
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.previews >= 1)
    });
    h.run_steps(5);
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert!(d.error.is_none(), "{:?}", d.error);
    let doc = &h.state().shell.docs[0];
    let preview = doc.preview.clone().expect("a preview");
    let preview = &preview;
    let names: Vec<&str> = preview.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["Solid1", "Mould Cavity", "Mould Core"]);
    let (part, cavity, core) = (
        named(preview, "Solid1"),
        named(preview, "Mould Cavity"),
        named(preview, "Mould Core"),
    );
    // the cavity half see-through, the core half solid, in colours of their own
    let opacity = cavity.surface.as_ref().map_or(1.0, |s| s.opacity);
    assert!(opacity > 0.0 && opacity < 0.6, "cavity opacity {opacity}");
    assert!(core.surface.as_ref().is_none_or(|s| s.opacity >= 1.0));
    assert_eq!(cavity.colour, MOULD_CAVITY_COLOUR);
    assert_eq!(core.colour, MOULD_CORE_COLOUR);
    assert_ne!(part.colour, cavity.colour);
    assert_ne!(part.colour, core.colour);
    // in the frame of the picture: the part where it is drawn, both halves round it across, the
    // cavity half from the parting face up over the part, the core half from under the part up
    // into it (its pin fills the open lid) and not as high as the cavity half
    let (pb, cb, kb) = (bounds(part), bounds(cavity), bounds(core));
    assert!(same(pb, shown_part), "{pb:?} against {shown_part:?}");
    for (what, b) in [("cavity", cb), ("core", kb)] {
        for k in 0..2 {
            assert!(
                b.0[k] < pb.0[k] && b.1[k] > pb.1[k],
                "the {what} half goes round the part across: {b:?} and {pb:?}"
            );
        }
    }
    assert!(
        (cb.0[2] - pb.0[2]).abs() < 1e-6 && cb.1[2] > pb.1[2] + 1.0,
        "the cavity half: {cb:?}, the part {pb:?}"
    );
    assert!(
        kb.0[2] < pb.0[2] - 1.0 && kb.1[2] > pb.0[2] + 1.0 && kb.1[2] < pb.1[2],
        "the core half: {kb:?}, the part {pb:?}"
    );

    // drawn: the picture is not empty, and the top of the lid shows through the cavity half
    let card = Card::read(&mut h);
    card.dump("lid-preview.ppm");
    assert!(
        card.drawn() > before,
        "the preview fills more of the picture than the lid alone: {} against {before}",
        card.drawn()
    );
    let (w, hh) = (f64::from(card.w), f64::from(card.h));
    let top = [
        0.5 * (pb.0[0] + pb.1[0]),
        0.5 * (pb.0[1] + pb.1[1]),
        pb.1[2],
    ];
    let (x, y, _) = h.state().shell.docs[0]
        .camera
        .project(top, w, hh)
        .expect("in front of the eye");
    let p = card.at(x, y);
    assert!(!card.is_bg(p), "the middle of the lid is drawn: {p:?}");
    // the lid's own colour (more red than blue) through the blue glass; a solid cavity half
    // would be blue there
    assert!(
        i32::from(p[0]) > i32::from(p[2]) + 10,
        "the top of the lid shows through the cavity half: {p:?} (lid {:?}, cavity {:?})",
        part.colour,
        cavity.colour
    );
}

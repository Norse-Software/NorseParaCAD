#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Appearance window driven with the mouse: a finish from the library on the whole part, a
//! different one on a face clicked in the 3D view, an image brought in through the file dialog
//! and laid on with its tile size, turn and offset, an own colour, the look taken away again, and
//! undo. What the part has is read back from the session with `part.surfaces`, the way an agent
//! would see it. (F13.2d.)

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
use sf_viewport::Element;

static N: AtomicUsize = AtomicUsize::new(0);

/// A window with a part that is a box 40 x 30 x 20 (from the origin), seen whole, and the folder
/// the session keeps to.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-appearance-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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

fn surfaces(h: &Harness<'static, App>) -> Value {
    let r = call(h, "part.surfaces", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    r["result"].clone()
}

/// Step the window until the session's surfaces say what `ok` wants (and the window has nothing
/// on its way), then give back what they say.
fn until(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        let s = surfaces(h);
        let idle = h.state().shell.surf.as_ref().is_none_or(|w| w.writes == 0);
        if ok(&s) && idle {
            h.run_steps(5);
            return s;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: {s}"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

/// Open the window with the Appearance button of the Inspect tab of the ribbon (the quick bar
/// has one too, higher up).
fn open(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 2;
    h.run_steps(3);
    let at = h
        .get_all_by_role_and_label(egui::accesskit::Role::Button, "Appearance")
        .map(|n| n.rect().center())
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .expect("the ribbon's button");
    click(h, at);
    settle(h, "the library", |a| {
        a.shell
            .surf
            .as_ref()
            .is_some_and(|s| !s.library.is_empty() && s.surfaces.is_some())
    });
    h.run_steps(3);
}

/// Click a control of the window. The library list scrolls when the view is short (the window
/// gives it what the view has left), so the control is brought into sight first and clicked once
/// it has come to rest.
fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    let mut last = h.get_by_label(label).rect();
    let mut still = 0;
    for _ in 0..80 {
        h.step();
        let now = h.get_by_label(label).rect();
        still = if now == last { still + 1 } else { 0 };
        if still >= 8 {
            break;
        }
        last = now;
    }
    let at = h.get_by_label(label).rect().center();
    click(h, at);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn body0(s: &Value) -> &Value {
    &s["bodies"][0]
}

#[test]
fn a_finish_from_the_library_goes_on_the_whole_part() {
    let (mut h, _) = window();
    let before = surfaces(&h);
    assert_eq!(body0(&before)["assigned"], Value::Null);
    assert_eq!(body0(&before)["effective"]["source"], "default");
    open(&mut h);
    // it starts on the whole part, and says what the part has now
    assert_eq!(
        h.state().shell.surf.as_ref().unwrap().aim,
        sf_gui::surfaceui::Aim::Part
    );
    press(&mut h, "Brass appearance");
    let s = until(&mut h, "brass", |s| {
        body0(s)["assigned"]["appearance"] == "Brass"
    });
    let e = &body0(&s)["effective"];
    assert_eq!(e["appearance"], "Brass");
    assert_eq!(e["source"], "body");
    assert_eq!(e["colour"], json!([201, 169, 75]));
    assert_eq!(s["faces"], json!([]), "no face has its own");
    // given to every body (`*`): a body made later has it too
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5, "origin": [100, 0, 0], "operation": "new"}),
    );
    let s = surfaces(&h);
    assert_eq!(s["bodies"].as_array().unwrap().len(), 2);
    assert_eq!(s["bodies"][1]["effective"]["appearance"], "Brass");
    // one command was sent for the one click, and the window reads it back
    assert_eq!(h.state().shell.surf.as_ref().unwrap().sends, 1);
    settle(&mut h, "the read-out", |a| {
        a.shell
            .surf
            .as_ref()
            .and_then(|w| w.now(&sf_gui::surfaceui::Spot::Part))
            .is_some_and(|(a, _)| a["appearance"] == "Brass")
    });
    h.run_steps(3);
    h.get_by_label("Look now: Now: Brass (from the body)");
    // the quick-access bar says it
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Brass");
    // another finish replaces it
    press(&mut h, "Copper appearance");
    let s = until(&mut h, "copper", |s| {
        body0(s)["assigned"]["appearance"] == "Copper"
    });
    assert_eq!(body0(&s)["effective"]["colour"], json!([184, 115, 51]));
}

/// Click the top face of the box in the 3D view; the number of the face picked.
fn pick_top(h: &mut Harness<'static, App>) -> usize {
    let at = on_screen(h, [20.0, 15.0, 20.0]);
    click(h, at);
    let d = &h.state().shell.docs[0];
    match d.selected {
        Some((b, Some(Element::Face(k)))) => {
            let m = d.body(b).unwrap().faces[k as usize].as_ref().unwrap();
            assert!(
                m.positions.chunks(3).all(|p| (p[2] - 20.0).abs() < 1e-9),
                "the face clicked is the top"
            );
            k as usize
        }
        other => panic!("a click on the top face selects it, got {other:?}"),
    }
}

#[test]
fn a_face_clicked_in_the_view_gets_its_own_finish_and_undo_takes_it_away() {
    let (mut h, _) = window();
    open(&mut h);
    press(&mut h, "Brass appearance");
    until(&mut h, "brass", |s| {
        body0(s)["assigned"]["appearance"] == "Brass"
    });
    // the face choice waits for a face
    assert!(
        h.get_by_label("The selected face")
            .accesskit_node()
            .is_disabled()
    );
    let top = pick_top(&mut h);
    press(&mut h, "The selected face");
    assert_eq!(
        h.state().shell.surf.as_ref().unwrap().aim,
        sf_gui::surfaceui::Aim::Face
    );
    press(&mut h, "Copper appearance");
    let s = until(&mut h, "the face", |s| {
        s["faces"].as_array().is_some_and(|f| f.len() == 1)
    });
    let f = &s["faces"][0];
    assert_eq!(f["index"], json!(top), "the face clicked: {s}");
    assert_eq!(f["resolved"], true);
    assert_eq!(f["surface"]["appearance"], "Copper");
    assert_eq!(f["effective"]["source"], "face");
    assert_eq!(f["effective"]["colour"], json!([184, 115, 51]));
    // the rest of the part keeps its finish
    assert_eq!(body0(&s)["effective"]["appearance"], "Brass");
    // and the 3D view draws the face so
    settle(&mut h, "the face drawn in copper", |a| {
        a.shell.docs[0].bodies[0]
            .face_surfaces
            .get(&(top as u32))
            .is_some_and(|f| f.colour == Some([184, 115, 51]))
    });
    settle(&mut h, "the read-out", |a| {
        a.shell
            .surf
            .as_ref()
            .and_then(|w| w.surfaces.as_ref())
            .is_some_and(|s| s["faces"].as_array().is_some_and(|f| f.len() == 1))
    });
    h.run_steps(3);
    h.get_by_label("Look now: Now: Copper (from the face)");
    // undo takes the last one away, the face's, and leaves the part's
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    let s = until(&mut h, "the undo", |s| s["faces"] == json!([]));
    assert_eq!(body0(&s)["assigned"]["appearance"], "Brass");
    // and the window reads it again by itself
    settle(&mut h, "the window sees the undo", |a| {
        a.shell
            .surf
            .as_ref()
            .and_then(|w| w.surfaces.as_ref())
            .is_some_and(|s| s["faces"] == json!([]))
    });
    h.run_steps(3);
    h.get_by_label("Look now: Now: Brass (from the body)");
}

#[test]
fn the_selected_body_gets_a_finish_of_its_own() {
    let (mut h, _) = window();
    open(&mut h);
    assert!(
        h.get_by_label("The selected body")
            .accesskit_node()
            .is_disabled()
    );
    pick_top(&mut h);
    press(&mut h, "The selected body");
    press(&mut h, "Chrome appearance");
    let s = until(&mut h, "chrome", |s| {
        body0(s)["assigned"]["appearance"] == "Chrome"
    });
    let name = body0(&s)["name"].as_str().unwrap().to_owned();
    assert_eq!(body0(&s)["effective"]["source"], "body");
    // it went on the body by name, not on `*`
    let r = call(&h, "part.clear_surface", json!({"body": "*"}));
    assert_eq!(r["result"]["cleared"], 0, "{r}");
    let r = call(&h, "part.clear_surface", json!({"body": name}));
    assert_eq!(r["result"]["cleared"], 1, "{r}");
}

fn write_png(path: &std::path::Path, w: u32, hgt: u32) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, hgt);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().unwrap();
    let data: Vec<u8> = (0..w * hgt * 3).map(|i| (i * 37 % 256) as u8).collect();
    wr.write_image_data(&data).unwrap();
}

/// The Rotation, Opacity or Gloss slider: where on it a fraction of the way along is.
fn along(h: &Harness<'static, App>, label: &str, t: f32) -> egui::Pos2 {
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, label)
        .rect();
    egui::pos2(r.left() + r.width() * t, r.center().y)
}

#[test]
fn an_image_is_brought_in_through_the_file_dialog_laid_on_and_its_tiles_set() {
    let (mut h, project) = window();
    write_png(&project.join("tiles.png"), 4, 2);
    h.state_mut().shell.last_folder = Some(project.clone());
    open(&mut h);
    h.get_by_label("The part has no textures yet.");
    press(&mut h, "Import an image");
    h.run_steps(8);
    assert!(h.state().shell.picking.is_some(), "the file dialog is open");
    h.get_all_by_role(egui::accesskit::Role::Button)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("tiles.png"))
        })
        .expect("the image in the list")
        .click();
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    settle(&mut h, "the texture", |a| {
        a.shell
            .surf
            .as_ref()
            .is_some_and(|s| s.textures.iter().any(|t| t.name == "tiles"))
    });
    let t = call(&h, "texture.list", json!({}));
    assert_eq!(t["result"]["textures"][0]["name"], "tiles");
    assert_eq!(t["result"]["textures"][0]["width"], 4);
    assert_eq!(t["result"]["textures"][0]["height"], 2);
    h.run_steps(3);
    h.get_by_label("Imported tiles (4 x 2 px)");
    // a second image of the same name gets a number
    press(&mut h, "Import an image");
    h.run_steps(8);
    h.get_all_by_role(egui::accesskit::Role::Button)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("tiles.png"))
        })
        .unwrap()
        .click();
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the second texture", |a| {
        a.shell
            .surf
            .as_ref()
            .is_some_and(|s| s.textures.iter().any(|t| t.name == "tiles 2"))
    });
    h.run_steps(3);
    // laid on the whole part
    press(&mut h, "Texture tiles");
    let s = until(&mut h, "the texture on", |s| {
        body0(s)["assigned"]["texture"] == "tiles"
    });
    assert_eq!(body0(&s)["effective"]["texture"], "tiles");
    assert_eq!(body0(&s)["effective"]["scale_mm"], 50.0, "the default tile");
    // the tile size typed
    type_in(&mut h, "Tile size (mm)", "25");
    let s = until(&mut h, "the tile size", |s| {
        body0(s)["assigned"]["scale_mm"] == 25.0
    });
    assert_eq!(body0(&s)["effective"]["scale_mm"], 25.0);
    assert_eq!(body0(&s)["assigned"]["texture"], "tiles", "the rest stays");
    // the offset
    type_in(&mut h, "Offset x (mm)", "3.5");
    type_in(&mut h, "Offset y (mm)", "-2");
    let s = until(&mut h, "the offset", |s| {
        body0(s)["assigned"]["offset_mm"] == json!([3.5, -2.0])
    });
    assert_eq!(body0(&s)["assigned"]["scale_mm"], 25.0);
    // a click half way along the rotation slider (0 to 360) turns it 180 degrees
    let at = along(&h, "Rotation (degrees)", 0.5);
    click(&mut h, at);
    let s = until(&mut h, "the turn", |s| {
        body0(s)["assigned"]["rotation_deg"] == 180.0
    });
    assert_eq!(body0(&s)["effective"]["rotation_deg"], 180.0);
    // and half way along opacity is half see-through
    let at = along(&h, "Opacity", 0.5);
    click(&mut h, at);
    let s = until(&mut h, "the opacity", |s| {
        body0(s)["assigned"]["opacity"] == 0.5
    });
    assert_eq!(body0(&s)["effective"]["opacity"], 0.5);
    assert_eq!(body0(&s)["assigned"]["rotation_deg"], 180.0);
    // the projection from the drop-down
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Projection")
        .click();
    h.run_steps(3);
    h.get_by_label("planar").click();
    let s = until(&mut h, "the projection", |s| {
        body0(s)["assigned"]["projection"] == "planar"
    });
    assert_eq!(body0(&s)["effective"]["projection"], "planar");
    assert_eq!(body0(&s)["assigned"]["scale_mm"], 25.0);
    // texture.list says one surface uses it
    let t = call(&h, "texture.list", json!({}));
    let used: Vec<u64> = t["result"]["textures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["used_by"].as_u64().unwrap())
        .collect();
    assert_eq!(used, vec![1, 0]);
    // Remove the look: back to nothing chosen
    press(&mut h, "Remove the look");
    let s = until(&mut h, "the look gone", |s| body0(s)["assigned"].is_null());
    assert_eq!(body0(&s)["effective"]["source"], "default");
    assert_eq!(body0(&s)["effective"]["texture"], Value::Null);
    settle(&mut h, "the note", |a| {
        a.shell
            .surf
            .as_ref()
            .is_some_and(|s| s.note == "The look is removed")
    });
    // and the window shows the defaults again
    h.run_steps(3);
    let w = h.state().shell.surf.as_ref().unwrap();
    assert_eq!(w.draft, sf_core::appearances::Surface::default());
}

#[test]
fn an_own_colour_typed_or_with_the_gloss_slider() {
    let (mut h, _) = window();
    open(&mut h);
    // nothing typed: the button waits
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Use own colour")
            .accesskit_node()
            .is_disabled()
    );
    type_in(&mut h, "Own colour", "#336699");
    press(&mut h, "Use own colour");
    let s = until(&mut h, "the colour", |s| {
        body0(s)["assigned"]["colour"] == json!([0x33, 0x66, 0x99])
    });
    assert_eq!(body0(&s)["effective"]["colour"], json!([51, 102, 153]));
    assert_eq!(body0(&s)["effective"]["source"], "body");
    // gloss: the right end of the slider is full gloss, the middle half
    let at = along(&h, "Gloss", 0.995);
    click(&mut h, at);
    let s = until(&mut h, "full gloss", |s| {
        body0(s)["assigned"]["gloss"] == 1.0
    });
    assert_eq!(body0(&s)["effective"]["gloss"], 1.0);
    let at = along(&h, "Gloss", 0.5);
    click(&mut h, at);
    let s = until(&mut h, "half gloss", |s| {
        body0(s)["assigned"]["gloss"] == 0.5
    });
    assert_eq!(body0(&s)["assigned"]["colour"], json!([51, 102, 153]));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "#336699");
}

#[test]
fn every_control_of_the_window_is_inside_it_and_on_the_screen() {
    let (mut h, _) = window();
    open(&mut h);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0));
    let win = h.state().shell.surf.as_ref().unwrap().rect.unwrap();
    assert!(screen.contains_rect(win), "{win:?}");
    use egui::accesskit::Role;
    let labels = [
        (Role::RadioButton, "Whole part"),
        (Role::RadioButton, "The selected body"),
        (Role::RadioButton, "The selected face"),
        (Role::Button, "Brushed steel appearance"),
        (Role::Button, "Brass appearance"),
        (Role::Button, "Import an image"),
        (Role::ComboBox, "Projection"),
        (Role::TextInput, "Tile size (mm)"),
        (Role::TextInput, "Offset x (mm)"),
        (Role::TextInput, "Offset y (mm)"),
        (Role::Slider, "Rotation (degrees)"),
        (Role::Slider, "Opacity"),
        (Role::Slider, "Gloss"),
        (Role::ColorWell, "Pick a colour"),
        (Role::TextInput, "Own colour"),
        (Role::Button, "Use own colour"),
        (Role::Button, "Remove the look"),
    ];
    for (role, l) in labels {
        let r = h.get_by_role_and_label(role, l).rect();
        assert!(
            win.expand(1.0).contains_rect(r),
            "{l} at {r:?} is outside the window {win:?}"
        );
    }
    // every control has a name
    for role in [
        egui::accesskit::Role::Button,
        egui::accesskit::Role::TextInput,
        egui::accesskit::Role::Slider,
        egui::accesskit::Role::ComboBox,
        egui::accesskit::Role::RadioButton,
    ] {
        for n in h.query_all_by_role(role) {
            if win.contains_rect(n.rect()) {
                assert!(
                    n.accesskit_node().label().is_some_and(|l| !l.is_empty()),
                    "a {role:?} in the window has no name"
                );
            }
        }
    }
    // and a window that is closed stops working
    h.state_mut().shell.appearance_open = false;
    h.run_steps(3);
    assert!(h.state().shell.surf.is_none());
}

#[test]
fn a_change_made_while_one_is_on_its_way_waits_for_its_answer() {
    let (mut h, _) = window();
    open(&mut h);
    // hold the session busy, so the first answer cannot come back yet
    let host = std::sync::Arc::clone(&h.state().shell.live.as_ref().unwrap().host);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let busy = std::thread::spawn(move || {
        host.run(move |_, _| {
            let _ = wait.recv_timeout(Duration::from_secs(15));
        })
    });
    std::thread::sleep(Duration::from_millis(50));
    press(&mut h, "Brass appearance");
    press(&mut h, "Copper appearance");
    press(&mut h, "Chrome appearance");
    h.run_steps(5);
    let w = h.state().shell.surf.as_ref().unwrap();
    assert_eq!(w.sends, 1, "one is on its way, the next waits");
    assert_eq!(w.writes, 1);
    assert_eq!(w.draft.appearance.as_deref(), Some("Chrome"));
    go.send(()).unwrap();
    busy.join().unwrap();
    // then the last choice goes, and only it: the one in between was never sent
    let s = until(&mut h, "chrome", |s| {
        body0(s)["assigned"]["appearance"] == "Chrome"
    });
    assert_eq!(body0(&s)["effective"]["source"], "body");
    assert_eq!(h.state().shell.surf.as_ref().unwrap().sends, 2);
}

#[test]
fn what_an_agent_put_on_is_shown_and_kept_when_one_thing_is_changed() {
    let (mut h, _) = window();
    let r = call(
        &h,
        "part.set_surface",
        json!({"body": "*", "appearance": "Walnut", "scale_mm": 80, "rotation_deg": 30}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    open(&mut h);
    settle(&mut h, "the window takes it in", |a| {
        a.shell
            .surf
            .as_ref()
            .is_some_and(|s| s.draft.appearance.as_deref() == Some("Walnut"))
    });
    h.run_steps(3);
    // the fields say the numbers the part has
    let tile = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Tile size (mm)")
        .accesskit_node()
        .value()
        .unwrap_or_default();
    assert_eq!(tile, "80");
    h.get_by_label("Look now: Now: Walnut (from the body)");
    // half opacity, and the rest stays as the agent left it
    let at = along(&h, "Opacity", 0.5);
    click(&mut h, at);
    let s = until(&mut h, "the opacity", |s| {
        body0(s)["assigned"]["opacity"] == 0.5
    });
    let a = &body0(&s)["assigned"];
    assert_eq!(a["appearance"], "Walnut");
    assert_eq!(a["scale_mm"], 80.0);
    assert_eq!(a["rotation_deg"], 30.0);
    assert_eq!(h.state().shell.surf.as_ref().unwrap().sends, 1);
}

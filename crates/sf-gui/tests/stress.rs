#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Stress check window done with the mouse (F17.2): it is opened from the Inspect tab, a
//! material is picked from its list, a support and a load are put on faces clicked in the 3D
//! view, Run gives the status, the safety factor and the colour map, and the window says all
//! along that the result is indicative. The button is grey, with the reason, when an assembly
//! is in front.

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

/// The index of the Inspect tab among the tabs of a part.
const INSPECT: usize = 2;

const DISCLAIMER: &str = "Indicative result, not a certification";

/// A part with a box 10 x 100 x 5 from the origin (a beam along y), fitted in the view (which looks from +x, -y
/// and above).
fn window() -> Harness<'static, App> {
    window_in().0
}

/// The same, and the project folder of its session.
fn window_in() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-stress-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.clone();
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
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 100, "c": 5}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    (h, folder)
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

fn open(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = INSPECT;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Stress check")
        .click();
    h.run_steps(3);
    settle(h, "the materials", |a| !a.shell.stress.materials.is_empty());
    settle(h, "the setup", |a| a.shell.stress.setup.is_some());
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// Click a button of the window, scrolled into sight first (the window scrolls when it is
/// taller than the view).
fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .scroll_to_me();
    h.run_steps(8);
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

/// Wait for the session to answer what the window sent last.
fn wait_setup(h: &mut Harness<'static, App>, supports: usize, loads: usize) {
    settle(h, "the setup", |a| {
        a.shell.stress.setup.as_ref().is_some_and(|s| {
            s["supports"].as_array().map_or(0, Vec::len) == supports
                && s["loads"].as_array().map_or(0, Vec::len) == loads
        })
    });
    h.run_steps(3);
}

/// The text of a label on screen that holds `text`.
fn label_with(h: &Harness<'static, App>, text: &str) -> Option<String> {
    h.query_all_by_role(egui::accesskit::Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .find(|v| v.contains(text))
}

/// Click a face in the view; it must become the selection (and not be under the window).
fn select_face(h: &mut Harness<'static, App>, p: [f64; 3]) {
    let at = on_screen(h, p);
    let before = h.state().shell.docs[0].selected_set();
    press(h, at);
    let d = &h.state().shell.docs[0];
    assert!(d.face_selected(), "no face was picked at {p:?}");
    assert_ne!(
        d.selected_set(),
        before,
        "the click at {p:?} did not pick a new face"
    );
}

#[test]
fn the_check_is_set_up_with_the_mouse_and_run_and_says_it_is_indicative() {
    let mut h = window();
    open(&mut h);
    assert!(h.state().shell.stress.open);
    // the disclaimer is on screen from the start
    assert!(label_with(&h, DISCLAIMER).is_some());
    // no face selected yet: the buttons are grey
    let add = h.get_by_role_and_label(egui::accesskit::Role::Button, "Add support");
    assert!(add.accesskit_node().is_disabled());
    choose(&mut h, "Material", "Steel S235");
    settle(&mut h, "the material", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["material_used"] == "Steel S235")
    });
    // the end face at y = 0 (towards the eye, clear of the window) is held, fixed
    select_face(&mut h, [5.0, 0.0, 2.5]);
    choose(&mut h, "Support kind", "Fixed");
    click(&mut h, "Add support");
    wait_setup(&mut h, 1, 0);
    // a force of 100 N down on the top face
    // (any place on the top face: the force acts at its centroid, y = 50)
    select_face(&mut h, [5.0, 20.0, 5.0]);
    choose(&mut h, "Load kind", "Force");
    let size = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Load size");
    size.click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Load size")
        .type_text("100");
    h.run_steps(3);
    choose(&mut h, "Direction", "-Z (down)");
    click(&mut h, "Add load");
    wait_setup(&mut h, 1, 1);
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.add_load");
    assert_eq!(args["magnitude"], json!(100.0));
    assert_eq!(args["direction"], json!([0.0, 0.0, -1.0]));
    // the setup is listed in the window
    assert!(label_with(&h, "S1 Fixed face").is_some());
    assert!(label_with(&h, "L1 Force").is_some());
    // Run
    let before = h.state().shell.stress.answers;
    click(&mut h, "Run");
    settle(&mut h, "the check", |a| a.shell.stress.answers > before);
    h.run_steps(5);
    let r = h.state().shell.stress.result.clone().expect("a result");
    assert_eq!(r["disclaimer"], DISCLAIMER);
    // held at y = 0, the load at y = 50 on top: sigma = 6 F 50 / (b h^2) = 120 MPa
    let sigma = r["beam"]["max_sigma_mpa"].as_f64().unwrap();
    assert!((sigma - 120.0).abs() < 1.2, "{sigma}");
    assert_eq!(r["status"], "marginal");
    let status = label_with(&h, "Status: marginal").expect("the status on screen");
    assert!(status.contains("Smallest safety factor 1.9"), "{status}");
    assert!(label_with(&h, "Largest stress 120").is_some());
    assert!(label_with(&h, DISCLAIMER).is_some());
    assert!(label_with(&h, "Safety factor scale").is_some());
    // the colour map is painted over the view
    assert!(h.state().shell.stress.painted > 0);
    // off with the box, on again
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show colour map")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().shell.stress.painted, 0);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show colour map")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.stress.painted > 0);
    // the load is taken away: the result goes, Run says what is missing
    click(&mut h, "Remove L1");
    wait_setup(&mut h, 1, 0);
    assert!(h.state().shell.stress.result.is_none());
    assert_eq!(h.state().shell.stress.painted, 0);
    let before = h.state().shell.stress.answers;
    click(&mut h, "Run");
    settle(&mut h, "the check", |a| a.shell.stress.answers > before);
    h.run_steps(3);
    let e = h.state().shell.stress.error.clone().unwrap();
    assert!(e.contains("no load"), "{e}");
    click(&mut h, "Close");
    assert!(!h.state().shell.stress.open);
}

#[test]
fn the_button_is_grey_for_an_assembly_and_says_why() {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-stress-asm-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Assembly1.sforge", Kind::Assembly, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    assert_eq!(
        shell.why_grey("Stress check").as_deref(),
        Some("Needs a part: open or make one")
    );
    shell.stress_open();
    assert!(!shell.stress.open);
    assert!(shell.status.contains("open a part"), "{}", shell.status);
    // with a part in front it can be pressed
    let mut h = window();
    assert!(h.state().shell.can_run("Stress check"));
    h.state_mut().shell.ribbon_tab = INSPECT;
    h.run_steps(3);
    let b = h.get_by_role_and_label(egui::accesskit::Role::Button, "Stress check");
    assert!(!b.accesskit_node().is_disabled());
}

#[test]
fn the_safety_colours_run_from_red_through_yellow_to_green() {
    use sf_gui::analysisui::safety_colour;
    assert_eq!(safety_colour(Some(0.5)), [220, 40, 40]);
    assert_eq!(safety_colour(Some(1.0)), [220, 40, 40]);
    assert_eq!(safety_colour(Some(1.2)), [240, 130, 40]);
    assert_eq!(safety_colour(Some(2.0)), [240, 210, 60]);
    assert_eq!(safety_colour(Some(3.0)), [60, 180, 90]);
    assert_eq!(safety_colour(Some(40.0)), [60, 180, 90]);
    assert_eq!(safety_colour(None), [60, 180, 90]);
    // half way from 2 to 3
    assert_eq!(safety_colour(Some(2.5)), [150, 195, 75]);
}

/// The setup's options as the window holds them.
fn options(h: &Harness<'static, App>) -> Value {
    h.state()
        .shell
        .stress
        .setup
        .as_ref()
        .map_or(Value::Null, |s| s["options"].clone())
}

#[test]
fn the_beam_options_the_body_and_the_report_are_chosen_with_the_mouse() {
    let (mut h, project) = window_in();
    // a second beam beside the first: 10 x 60 x 4 at x = 40, its own body
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 60, "c": 4, "operation": "new",
               "origin": [40, 0, 0], "body_name": "Second"}),
    );
    settle(&mut h, "two bodies", |a| a.shell.docs[0].bodies.len() == 2);
    open(&mut h);
    choose(&mut h, "Material", "Steel S235");
    // each beam held at y = 0 with a force down at its far end
    for (near, tip, f) in [
        ([5.0, 0.0, 2.5], [5.0, 100.0, 2.5], 100.0),
        ([45.0, 0.0, 2.0], [45.0, 60.0, 2.0], 40.0),
    ] {
        call(
            &h,
            "analysis.add_support",
            json!({"face": {"near": near}, "kind": "fixed"}),
        );
        call(
            &h,
            "analysis.add_load",
            json!({"kind": "force", "face": {"near": tip}, "magnitude": f, "direction": [0, 0, -1]}),
        );
    }
    // the window asks for the setup again when the material is chosen
    choose(&mut h, "Material", "Steel S355");
    wait_setup(&mut h, 2, 2);
    // the beam options
    choose(&mut h, "Beam axis", "Y");
    settle(&mut h, "the axis", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["axis"] == json!([0.0, 1.0, 0.0]))
    });
    choose(&mut h, "Buckling K", "Fixed-pinned (K = 0.7)");
    settle(&mut h, "K", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["buckling_k"] == json!(0.7))
    });
    choose(&mut h, "Two supports", "Clamped-clamped");
    settle(&mut h, "clamped", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["two_supports"] == "clamped")
    });
    assert_eq!(
        sf_gui::analysisui::option_names(&options(&h)),
        ("Y", "Fixed-pinned (K = 0.7)", "Clamped-clamped")
    );
    choose(&mut h, "Two supports", "Simply supported");
    settle(&mut h, "simple", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["two_supports"].is_null())
    });
    choose(&mut h, "Buckling K", "Auto");
    choose(&mut h, "Beam axis", "Auto");
    settle(&mut h, "auto", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["axis"].is_null() && s["options"]["buckling_k"].is_null())
    });
    // no result yet: nothing to save
    let save = h.get_by_role_and_label(egui::accesskit::Role::Button, "Save report");
    assert!(save.accesskit_node().is_disabled());
    // the second body, chosen in the list, run
    choose(&mut h, "Body", "Second");
    assert_eq!(h.state().shell.stress.body.as_deref(), Some("Second"));
    let before = h.state().shell.stress.answers;
    click(&mut h, "Run");
    settle(&mut h, "the check", |a| a.shell.stress.answers > before);
    h.run_steps(5);
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.check");
    assert_eq!(args["body"], "Second");
    let r = h.state().shell.stress.result.clone().expect("a result");
    assert_eq!(r["body"], "Second");
    // 40 N at 60 mm on 10 x 4: sigma = 6 F L / (b h^2) = 90 MPa
    let sigma = r["beam"]["max_sigma_mpa"].as_f64().unwrap();
    assert!((sigma - 90.0).abs() < 0.9, "{sigma}");
    assert!(label_with(&h, "Body: Second").is_some());
    // the colour map is of the second body only
    let o = h.state().shell.stress.overlay.clone().unwrap();
    assert!(o.positions.iter().all(|p| p[0] >= 40.0 - 1e-6));
    // Save report: the file dialog, then the place it gives
    click(&mut h, "Save report");
    h.run_steps(5);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportReport)
    );
    h.state_mut().shell.picking = None;
    let target = project.join("second-report.txt");
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::ExportReport, target.clone());
    settle(&mut h, "the report", |a| a.shell.stress.report.is_some());
    h.run_steps(3);
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.report");
    assert_eq!(args["body"], "Second");
    let text = std::fs::read_to_string(&target).unwrap();
    assert!(text.matches(DISCLAIMER).count() >= 2);
    assert!(text.contains("Body:      Second"), "{text}");
    assert!(project.join("second-report.png").exists());
    assert!(label_with(&h, "Report saved").is_some());
    assert!(
        h.state().shell.status.contains("Stress report saved"),
        "{}",
        h.state().shell.status
    );
}

#[test]
fn the_report_starts_by_the_document_and_never_in_the_home_folder() {
    use sf_gui::analysisui::report_folder;
    let temp = std::path::Path::new("/tmp");
    assert_eq!(
        report_folder(Some("/w/parts/a.sforge"), temp),
        std::path::Path::new("/w/parts")
    );
    assert_eq!(
        report_folder(None, temp),
        std::path::Path::new("/tmp/Norse ParaCAD")
    );
    assert_eq!(
        report_folder(Some("a.sforge"), temp),
        std::path::Path::new("/tmp/Norse ParaCAD")
    );
}

/// Whether the mesher library is there (else the finite element test is skipped, or fails with
/// SF_NETGEN_REQUIRE=1).
fn mesher() -> bool {
    match sf_netgen::Mesher::load() {
        Ok(_) => true,
        Err(e) => {
            assert!(
                std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
                "the mesher is required: {e}"
            );
            eprintln!("SKIPPED: {e}");
            false
        }
    }
}

#[test]
fn finite_elements_are_chosen_with_the_mouse_and_the_largest_deflection_is_marked() {
    if !mesher() {
        return;
    }
    let mut h = window();
    open(&mut h);
    choose(&mut h, "Material", "Steel S235");
    // held at y = 0, 100 N down on the top face
    select_face(&mut h, [5.0, 0.0, 2.5]);
    choose(&mut h, "Support kind", "Fixed");
    click(&mut h, "Add support");
    wait_setup(&mut h, 1, 0);
    select_face(&mut h, [5.0, 20.0, 5.0]);
    choose(&mut h, "Load kind", "Force");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Load size")
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Load size")
        .type_text("100");
    h.run_steps(3);
    choose(&mut h, "Direction", "-Z (down)");
    click(&mut h, "Add load");
    wait_setup(&mut h, 1, 1);
    // auto is the method at first, and the window says what it means
    assert_eq!(
        sf_gui::analysisui::method_name(&options(&h)),
        "Auto",
        "{}",
        options(&h)
    );
    assert!(label_with(&h, "Beam theory for a long, slender part").is_some());
    // the beam check (auto, a slender bar) marks the largest deflection at the tip:
    // F a^2 (3 L - a) / (6 E I) with the force at the face's centroid, a = 50 = 0.476 mm
    let before = h.state().shell.stress.answers;
    click(&mut h, "Run");
    settle(&mut h, "the check", |a| a.shell.stress.answers > before);
    h.run_steps(5);
    let r = h.state().shell.stress.result.clone().unwrap();
    assert_eq!(r["method"], "beam");
    let marked = h.state().shell.stress.marked.clone();
    assert!(marked.contains(&"min".to_owned()), "{marked:?}");
    assert!(
        marked.contains(&"max deflection 0.476 mm".to_owned()),
        "{marked:?}"
    );
    // finite elements, chosen in the list
    choose(&mut h, "Method", "Finite elements");
    settle(&mut h, "the method", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["method"] == "fem")
    });
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.set_options");
    assert_eq!(args["method"], "fem");
    h.run_steps(3);
    assert!(label_with(&h, "Linear finite element analysis on a mesh").is_some());
    let before = h.state().shell.stress.answers;
    click(&mut h, "Run");
    settle(&mut h, "the finite element check", |a| {
        a.shell.stress.answers > before
    });
    h.run_steps(5);
    let r = h.state().shell.stress.result.clone().expect("a result");
    assert_eq!(r["method"], "fem", "{r}");
    assert_eq!(r["disclaimer"], DISCLAIMER);
    assert!(label_with(&h, DISCLAIMER).is_some());
    // the force is spread over the top face: w = 1 N/mm, tip w L^4 / (8 E I) = 0.571 mm
    let i = 10.0 * 5f64.powi(3) / 12.0;
    let want = 100f64.powi(4) / (8.0 * 210_000.0 * i);
    let delta = r["max_deflection"]["mm"].as_f64().unwrap();
    assert!((delta - want).abs() < 0.03 * want, "{delta} against {want}");
    let line = label_with(&h, "Largest von Mises stress").expect("the result on screen");
    assert!(line.contains("at the nodes, indicative"), "{line}");
    assert!(line.contains("mesh of"), "{line}");
    assert!(label_with(&h, "Status:").is_some());
    // the colour map is the mesh's surface, with both markers
    assert!(h.state().shell.stress.painted > 0);
    let marked = h.state().shell.stress.marked.clone();
    assert!(marked.contains(&"min".to_owned()), "{marked:?}");
    assert!(
        marked.contains(&sf_gui::analysisui::max_deflection_label(delta)),
        "{marked:?}"
    );
    // the colour map off: no markers either
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show colour map")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.stress.marked.is_empty());
    // back to auto with the mouse
    choose(&mut h, "Method", "Auto");
    settle(&mut h, "auto", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["method"].is_null())
    });
}

/// Put a finished result and its colour map in the window as an answer of the session would.
fn show_result(
    h: &mut Harness<'static, App>,
    result: Value,
    overlay: Option<sf_gui::analysisui::Overlay>,
) {
    let bodies: Vec<(u32, u64)> = h.state().shell.docs[0]
        .bodies
        .iter()
        .map(|b| (b.id, b.revision))
        .collect();
    let st = &mut h.state_mut().shell.stress;
    st.result = Some(result);
    st.overlay = overlay;
    st.made_for = bodies;
    h.run_steps(4);
}

#[test]
fn the_element_size_is_typed_in_the_window_and_sent_to_the_options() {
    let mut h = window();
    open(&mut h);
    assert!(options(&h)["mesh_size"].is_null());
    let field = |h: &Harness<'static, App>| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Element size")
            .accesskit_node()
            .value()
            .unwrap_or_default()
    };
    assert_eq!(field(&h), "");
    let type_in = |h: &mut Harness<'static, App>, text: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Element size")
            .click();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        if text.is_empty() {
            h.key_press(egui::Key::Backspace);
        } else {
            h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Element size")
                .type_text(text);
        }
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
    };
    type_in(&mut h, "8");
    settle(&mut h, "the size", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["mesh_size"] == json!(8.0))
    });
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.set_options");
    assert_eq!(args["mesh_size"], json!(8.0));
    h.run_steps(3);
    assert_eq!(field(&h), "8");
    // a number that is not allowed is not sent, and the window says what to type
    type_in(&mut h, "abc");
    let e = h.state().shell.stress.error.clone().expect("an error");
    assert!(e.contains("from 0.1 to 1000"), "{e}");
    assert_eq!(options(&h)["mesh_size"], json!(8.0));
    // the field goes back to what the setup holds
    h.run_steps(2);
    assert_eq!(field(&h), "8");
    // empty goes back to automatic
    type_in(&mut h, "");
    settle(&mut h, "automatic", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["mesh_size"].is_null())
    });
    assert_eq!(
        h.state().shell.stress.last.clone().unwrap().1["mesh_size"],
        json!(0.0)
    );
}

#[test]
fn the_element_size_has_a_short_and_a_long_tip() {
    let (short, long) = sf_gui::tips_data::tip("stress:Element size").expect("a tip");
    assert!(short.len() > 20 && long.len() > short.len());
    assert!(long.contains("Leave it empty"));
}

#[test]
fn an_answer_without_a_reliable_value_shows_no_numbers_and_no_colour_map() {
    let mut h = window();
    open(&mut h);
    let r = json!({
        "ok": true, "method": "beam", "reliable": false, "status": "no_reliable_value",
        "message": sf_gui::analysisui::NO_RELIABLE_VALUE,
        "min_safety": null, "weakest": {"kind": "none", "location": null},
        "max_deflection": {"mm": null, "location": null},
        "beam": {"max_sigma_mpa": 0.0, "max_deflection_mm": 0.0, "slender": false,
                 "span_mm": 100.0, "case": "cantilever"},
        "regions": [], "warnings": ["The finite element analysis could not be made (...)"],
    });
    show_result(&mut h, r, None);
    let line = label_with(&h, "No reliable value").expect("the words");
    assert!(line.contains("the body is not slender"), "{line}");
    assert!(
        line.contains("finite element analysis could not be made"),
        "{line}"
    );
    for number in [
        "Largest stress",
        "Smallest safety factor",
        "Largest von Mises",
        "safety factor 7",
    ] {
        assert!(label_with(&h, number).is_none(), "{number} is shown");
    }
    assert!(label_with(&h, "Safety factor scale").is_none());
    assert_eq!(h.state().shell.stress.painted, 0);
    assert!(h.state().shell.stress.marked.is_empty());
    // the warning that says why is there
    assert!(label_with(&h, "could not be made (").is_some());
}

#[test]
fn a_small_deflection_is_written_with_significant_digits_in_the_window_and_the_marker() {
    use sf_gui::analysisui::{max_deflection_label, sig};
    assert_eq!(sig(0.0002, 3), "0.000200");
    assert_eq!(sig(0.762, 3), "0.762");
    assert_eq!(sig(12.3456, 3), "12.3");
    assert_eq!(sig(1234.5, 3), "1234");
    assert_eq!(sig(0.0, 3), "0");
    assert_eq!(max_deflection_label(0.0002), "max deflection 0.000200 mm");
    let mut h = window();
    open(&mut h);
    let r = json!({
        "ok": true, "method": "beam", "reliable": true, "status": "ok", "min_safety": 5.0,
        "weakest": {"kind": "bending", "location": [5.0, 0.0, 2.5]},
        "max_deflection": {"mm": 0.0002, "location": [5.0, 100.0, 2.5]},
        "beam": {"max_sigma_mpa": 1.5, "max_deflection_mm": 0.0002,
                 "max_deflection_at": [5.0, 100.0, 2.5], "span_mm": 100.0, "case": "cantilever"},
        "regions": [], "warnings": [],
    });
    show_result(&mut h, r, Some(a_triangle()));
    let line = label_with(&h, "Largest stress").expect("the beam line");
    assert!(line.contains("largest deflection 0.000200 mm"), "{line}");
    assert!(
        h.state()
            .shell
            .stress
            .marked
            .contains(&"max deflection 0.000200 mm".to_owned())
    );
}

fn a_triangle() -> sf_gui::analysisui::Overlay {
    sf_gui::analysisui::Overlay {
        positions: vec![[0.0, 0.0, 5.0], [10.0, 0.0, 5.0], [10.0, 100.0, 5.0]],
        triangles: vec![[0, 1, 2]],
        safety: vec![Some(2.0), Some(2.0), Some(2.0)],
    }
}

#[test]
fn the_deflection_marker_text_stays_inside_the_view_and_clear_of_the_window() {
    let mut h = window();
    open(&mut h);
    let view = h.state().shell.viewport_rects[&0];
    let win = h.state().shell.stress.window_rect.expect("the window");
    // a model point whose screen position is just left of the window, level with it
    let mut found = None;
    let cam = h.state().shell.docs[0].camera;
    'scan: for i in -100..100 {
        for j in -100..100 {
            let p = [f64::from(i) * 5.0, f64::from(j) * 5.0, 2.5];
            let Some((sx, sy, _)) =
                cam.project(p, f64::from(view.width()), f64::from(view.height()))
            else {
                continue;
            };
            let at = egui::pos2(view.min.x + sx as f32, view.min.y + sy as f32);
            if at.x > win.min.x - 45.0
                && at.x < win.min.x - 10.0
                && at.y > win.min.y + 60.0
                && at.y < win.max.y - 60.0
            {
                found = Some((p, at));
                break 'scan;
            }
        }
    }
    let (p, at) = found.expect("a point beside the window");
    let r = json!({
        "ok": true, "method": "beam", "reliable": true, "status": "ok", "min_safety": 5.0,
        "weakest": {"kind": "bending", "location": [5.0, 0.0, 2.5]},
        "max_deflection": {"mm": 0.762, "location": p},
        "beam": {"max_sigma_mpa": 1.5, "max_deflection_mm": 0.762, "max_deflection_at": p,
                 "span_mm": 100.0, "case": "cantilever"},
        "regions": [], "warnings": [],
    });
    show_result(&mut h, r, Some(a_triangle()));
    h.run_steps(2);
    let st = &h.state().shell.stress;
    let (_, text) = st
        .marker_texts
        .iter()
        .find(|(w, _)| w.starts_with("max deflection"))
        .expect("the marker text")
        .clone();
    let win = st.window_rect.unwrap();
    assert!(text.max.x <= view.max.x, "{text:?} past the view {view:?}");
    assert!(text.max.x <= win.min.x, "{text:?} under the window {win:?}");
    assert!(
        text.max.x < at.x,
        "{text:?} should be left of the marker at {at:?}"
    );
}

/// The node limit is chosen in the window with the mouse: the list sends `node_limit`, a limit
/// above the default shows the line about memory and time, and the default takes it away again.
#[test]
fn the_node_limit_is_chosen_with_the_mouse_and_warns_above_the_default() {
    use sf_gui::analysisui::{NODE_LIMIT_WARNING, node_limit_text};
    let mut h = window();
    open(&mut h);
    assert!(options(&h)["node_limit"].is_null());
    assert!(label_with(&h, NODE_LIMIT_WARNING).is_none());
    // opened and chosen with pointer presses
    let pick = |h: &mut Harness<'static, App>, entry: &str| {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Node limit")
            .rect()
            .center();
        press(h, at);
        let at = h
            .get_all_by_label(entry)
            .last()
            .unwrap_or_else(|| panic!("{entry} in the list"))
            .rect()
            .center();
        press(h, at);
    };
    pick(&mut h, &node_limit_text(200_000));
    settle(&mut h, "the node limit", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["node_limit"] == json!(200_000))
    });
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.set_options");
    assert_eq!(args["node_limit"], json!(200_000));
    h.run_steps(3);
    assert!(label_with(&h, NODE_LIMIT_WARNING).is_some());
    // back to the default: the setup holds none, the line goes
    pick(&mut h, &node_limit_text(100_000));
    settle(&mut h, "the default limit", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["options"]["node_limit"].is_null())
    });
    h.run_steps(3);
    assert!(label_with(&h, NODE_LIMIT_WARNING).is_none());
}

/// Hovering the node limit shows its short tip; pressing the mouse wheel over it (a real middle
/// button press and release) shows the long one.
#[test]
fn the_node_limit_has_a_short_tip_and_a_long_one_on_the_mouse_wheel() {
    let (short, long) = sf_gui::tips_data::tip("stress:Node limit").expect("a tip");
    assert!(short.len() <= 60 && short.ends_with('.'));
    assert!(long.len() <= 330 && long.ends_with('.'));
    assert!(long.split(". ").count() <= 4, "{long}");
    let mut h = window();
    open(&mut h);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Node limit")
        .rect()
        .center();
    // the pointer rests on the box past the tooltip delay (half a second)
    h.hover_at(at);
    h.run_steps(15);
    h.get_by_label(short);
    assert!(
        h.query_by_label(long).is_none(),
        "the long text waits for the wheel"
    );
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(4);
    h.get_by_label(long);
}

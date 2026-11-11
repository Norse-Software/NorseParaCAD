#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An assembly in the window: the list of components and constraints, how free it is, and the
//! buttons that place, hold, hide, suppress and remove. What is seen is checked against what the
//! session says, and what the buttons do against the session.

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

/// A window on a session with a plate and a post saved as parts, and an empty assembly in front.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-assembly-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    for (name, size) in [("plate", [80, 60, 6]), ("post", [6, 6, 40])] {
        let d = call(&h, "part.new", json!({}))["doc"].clone();
        call(
            &h,
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{name}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    h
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
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn info(h: &Harness<'static, App>) -> sf_bridge::AssemblyInfo {
    let a = h.state().shell.active;
    h.state().shell.docs[a]
        .assembly
        .clone()
        .expect("an assembly")
}

fn wait_components(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the components", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components.len() == n)
    });
    h.run_steps(3);
}

fn place(h: &mut Harness<'static, App>, file: &str) {
    call(h, "assembly.place", json!({"path": file}));
}

#[test]
fn the_list_shows_components_constraints_and_the_freedom_left() {
    let mut h = window();
    h.get_by_label("None yet. Use Place to add a part.");
    place(&mut h, "plate.sforge");
    place(&mut h, "post.sforge");
    wait_components(&mut h, 2);
    // the first is held, the second free; a mate leaves the free one three ways to move
    h.get_by_label("plate:1  (grounded)");
    h.get_by_label("post:1");
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate",
        "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
        "b": {"occurrence": "post:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    settle(&mut h, "the constraint", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    h.run_steps(3);
    h.get_by_label("3 degrees of freedom");
    h.get_by_label("Mate:1: plate:1 to post:1");
    assert_eq!(
        h.get_by_label("Mate:1 offset").value().as_deref(),
        Some("0")
    );
    assert_eq!(info(&h).report.dof, Some(3));
}

#[test]
fn the_buttons_of_a_row_ground_hide_suppress_and_remove_through_the_session() {
    let mut h = window();
    place(&mut h, "plate.sforge");
    place(&mut h, "post.sforge");
    wait_components(&mut h, 2);
    let state = |h: &Harness<'static, App>, n: &str| {
        info(h)
            .components
            .into_iter()
            .find(|c| c.name == n)
            .unwrap()
    };
    // ground the post
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "post:1 grounded")
        .click();
    settle(&mut h, "grounded", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components[1].grounded)
    });
    h.run_steps(3);
    assert!(state(&h, "post:1").grounded);
    // hide it: it is still there, and the body is not drawn
    let bodies = h.state().shell.docs[h.state().shell.active].bodies.len();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "post:1 visible")
        .click();
    settle(&mut h, "hidden", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| !i.components[1].visible)
    });
    h.run_steps(3);
    assert!(h.state().shell.docs[h.state().shell.active].bodies.len() <= bodies);
    // suppress and bring back
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "post:1 suppressed")
        .click();
    settle(&mut h, "suppressed", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components[1].suppressed)
    });
    h.run_steps(3);
    h.get_by_label("post:1  (grounded)  (suppressed)");
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "post:1 suppressed")
        .click();
    settle(&mut h, "back", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| !i.components[1].suppressed)
    });
    // remove
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove post:1")
        .click();
    wait_components(&mut h, 1);
    assert_eq!(info(&h).components[0].name, "plate:1");
}

#[test]
fn the_ground_button_holds_the_selected_component_and_place_asks_for_a_file() {
    let mut h = window();
    place(&mut h, "plate.sforge");
    place(&mut h, "post.sforge");
    wait_components(&mut h, 2);
    // nothing selected: it says so
    h.state_mut().shell.run_command("Ground");
    assert!(
        h.state().shell.status.contains("select a component first"),
        "{}",
        h.state().shell.status
    );
    h.get_by_label("post:1").click();
    h.run_steps(3);
    h.state_mut().shell.run_command("Ground");
    settle(&mut h, "grounded", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components[1].grounded)
    });
    // and again lets it go
    h.state_mut().shell.run_command("Ground");
    settle(&mut h, "free", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| !i.components[1].grounded)
    });
    // Place opens the file chooser for an assembly; on a part it says it works on an assembly
    h.state_mut().shell.run_command("Place");
    h.run_steps(3);
    assert!(h.state().shell.picking.is_some());
}

fn body_named<'a>(h: &'a Harness<'static, App>, name: &str) -> &'a sf_viewport::Body {
    let d = &h.state().shell.docs[h.state().shell.active];
    d.bodies
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no body {name}"))
}

/// Select the face of a component whose nodes all lie at this height.
fn select_face_at(h: &mut Harness<'static, App>, name: &str, z: f64) -> u32 {
    let (id, k) = {
        let b = body_named(h, name);
        let k = b
            .faces
            .iter()
            .position(|f| {
                f.as_ref()
                    .is_some_and(|m| m.positions.chunks(3).all(|p| (p[2] - z).abs() < 1e-6))
            })
            .unwrap_or_else(|| panic!("no face of {name} at z = {z}"));
        (b.id, k as u32)
    };
    let a = h.state().shell.active;
    h.state_mut().shell.docs[a].selected = Some((id, Some(sf_viewport::Element::Face(k))));
    h.run_steps(2);
    k
}

fn use_selected(h: &mut Harness<'static, App>, for_field: &str) {
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        &format!("Use the selected face or edge for {for_field}"),
    )
    .click();
    h.run_steps(3);
}

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
}

fn plate_and_post(h: &mut Harness<'static, App>) {
    place(h, "plate.sforge");
    place(h, "post.sforge");
    wait_components(h, 2);
    settle(h, "the bodies", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 2
    });
}

#[test]
fn a_mate_is_made_from_two_selected_faces_with_a_preview_and_stands_the_post_on_the_plate() {
    let mut h = window();
    plate_and_post(&mut h);
    let depth = h.state().shell.live.as_ref().unwrap().undo.len();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Mate")
        .click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    // nothing chosen: it says what
    h.get_by_label("Choose: First face or edge (stays).");
    select_face_at(&mut h, "plate:1", 6.0);
    use_selected(&mut h, "First face or edge (stays)");
    h.get_by_label("Choose: Second face or edge (moves).");
    select_face_at(&mut h, "post:1", 0.0);
    use_selected(&mut h, "Second face or edge (moves)");
    settled_preview(&mut h);
    // the preview shows the post on the plate; the real assembly has it where it was
    let moved = h.state().shell.docs[h.state().shell.active]
        .preview
        .as_ref()
        .expect("a preview");
    let post = moved.iter().find(|b| b.name == "post:1").unwrap();
    let (lo, _) = sf_viewport::bounds_of(std::slice::from_ref(post)).unwrap();
    assert!((lo[2] - 6.0).abs() < 1e-6, "{lo:?}");
    assert!(
        (sf_viewport::bounds_of(std::slice::from_ref(body_named(&h, "post:1")))
            .unwrap()
            .0[2])
            .abs()
            < 1e-6
    );
    assert_eq!(info(&h).constraints.len(), 0);
    assert_eq!(
        h.state().shell.live.as_ref().unwrap().undo.len(),
        depth,
        "no undo step for a look"
    );
    // a distance: the preview follows
    h.get_by_role_and_label(
        egui::accesskit::Role::TextInput,
        "Distance between the faces (mm)",
    )
    .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(
        egui::accesskit::Role::TextInput,
        "Distance between the faces (mm)",
    )
    .type_text("5");
    h.run_steps(3);
    settled_preview(&mut h);
    let moved = h.state().shell.docs[h.state().shell.active]
        .preview
        .as_ref()
        .unwrap();
    let post = moved.iter().find(|b| b.name == "post:1").unwrap();
    assert!(
        (sf_viewport::bounds_of(std::slice::from_ref(post))
            .unwrap()
            .0[2]
            - 11.0)
            .abs()
            < 1e-6
    );
    // OK makes it: the post is held on the plate, three ways free, 5 above it
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    settle(&mut h, "the mate", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    h.run_steps(3);
    let i = info(&h);
    assert_eq!(i.constraints[0].kind, "mate");
    assert_eq!(i.constraints[0].offset, "5");
    assert!(
        (i.components[1].position[2] - 11.0).abs() < 1e-6,
        "{:?}",
        i.components[1].position
    );
    assert_eq!(i.report.dof, Some(3));
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

#[test]
fn flush_and_angle_make_the_pose_the_agents_command_makes() {
    for (button, kind, offset, label) in [
        ("Flush", "flush", "4", "Distance between the planes (mm)"),
        ("Angle", "angle", "30", "Angle (degrees)"),
    ] {
        let mut h = window();
        plate_and_post(&mut h);
        h.state_mut().shell.ribbon_tab = 1;
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::Button, button)
            .click();
        h.run_steps(3);
        let ka = select_face_at(&mut h, "plate:1", 6.0);
        use_selected(&mut h, "First face or edge (stays)");
        let kb = select_face_at(&mut h, "post:1", 40.0);
        use_selected(&mut h, "Second face or edge (moves)");
        type_into(&mut h, label, offset);
        settled_preview(&mut h);
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .click();
        settle(&mut h, "the constraint", |a| {
            a.shell.docs[a.shell.active]
                .assembly
                .as_ref()
                .is_some_and(|i| i.constraints.len() == 1)
        });
        h.run_steps(3);
        let ours = info(&h);
        assert_eq!(ours.constraints[0].kind, kind);
        // the same, by the command, in a second assembly of the same parts
        let second = call(&h, "assembly.new", json!({}))["doc"]
            .as_str()
            .unwrap()
            .to_owned();
        for f in ["plate.sforge", "post.sforge"] {
            call(&h, "assembly.place", json!({"doc": second, "path": f}));
        }
        call(
            &h,
            "assembly.constrain",
            json!({"doc": second, "kind": kind, "offset": offset,
            "a": {"occurrence": "plate:1", "face": {"index": ka}},
            "b": {"occurrence": "post:1", "face": {"index": kb}}}),
        );
        let theirs = call(&h, "assembly.info", json!({"doc": second}));
        let (p_ours, p_theirs) = (
            ours.components[1].position,
            [0, 1, 2].map(|i| {
                theirs["occurrences"][1]["placement"]["position"][i]
                    .as_f64()
                    .unwrap()
            }),
        );
        for i in 0..3 {
            assert!(
                (p_ours[i] - p_theirs[i]).abs() < 1e-6,
                "{button}: {p_ours:?} {p_theirs:?}"
            );
        }
        assert_eq!(
            ours.report.dof.map(|d| d as u64),
            theirs["report"]["dof"].as_u64()
        );
    }
}

#[test]
fn a_constraint_the_solver_cannot_hold_is_said_in_the_window_and_ok_waits() {
    let mut h = window();
    plate_and_post(&mut h);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Mate")
        .click();
    h.run_steps(3);
    // both sides on the same component: it cannot hold a part to itself
    select_face_at(&mut h, "plate:1", 6.0);
    use_selected(&mut h, "First face or edge (stays)");
    select_face_at(&mut h, "plate:1", 0.0);
    use_selected(&mut h, "Second face or edge (moves)");
    settled_preview(&mut h);
    let e = h.state().shell.dialog.as_ref().unwrap().error.clone();
    assert!(e.is_some(), "an error is shown");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(info(&h).constraints.len(), 0);
}

#[test]
fn a_component_is_moved_from_its_window_and_a_constraint_is_changed_in_the_list() {
    let mut h = window();
    plate_and_post(&mut h);
    // select the post in the list, then Move Body (the assembly's own)
    h.get_by_label("post:1").click();
    h.run_steps(3);
    h.state_mut().shell.run_command("Move Body");
    h.run_steps(3);
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().spec.button,
        "Move Component"
    );
    type_into(&mut h, "Place its origin at (mm) X", "30");
    type_into(&mut h, "Place its origin at (mm) Z", "7");
    settled_preview(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    settle(&mut h, "moved", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| (i.components[1].position[0] - 30.0).abs() < 1e-6)
    });
    assert!((info(&h).components[1].position[2] - 7.0).abs() < 1e-6);
    // a mate, then its distance changed in the list with Enter, flipped, left out, removed
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate",
        "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
        "b": {"occurrence": "post:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    settle(&mut h, "the mate", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    h.run_steps(3);
    type_into(&mut h, "Mate:1 offset", "3");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    settle(&mut h, "the offset", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints[0].offset == "3")
    });
    settle(&mut h, "the post up", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| (i.components[1].position[2] - 9.0).abs() < 1e-6)
    });
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Mate:1 left out")
        .click();
    settle(&mut h, "left out", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints[0].suppressed)
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove Mate:1")
        .click();
    settle(&mut h, "removed", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.is_empty())
    });
}

#[test]
fn the_parts_list_and_the_overlap_check_show_what_the_session_found() {
    let mut h = window();
    place(&mut h, "plate.sforge");
    place(&mut h, "plate.sforge");
    place(&mut h, "post.sforge");
    wait_components(&mut h, 3);
    // Place puts the second plate beside the first; set it back on top of the first on purpose
    call(
        &h,
        "assembly.move",
        json!({"occurrence": "plate:2", "position": [0, 0, 0]}),
    );
    h.run_steps(5);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Bill of Materials")
        .click();
    settle(&mut h, "the list", |a| a.shell.bom.is_some());
    h.run_steps(3);
    h.get_by_label("Bill of materials");
    let rows = h.state().shell.bom.clone().unwrap();
    // two lines: the plate twice and the post once
    assert_eq!(rows.len(), 2, "{rows:?}");
    let qty: Vec<u64> = rows
        .iter()
        .map(|r| r["quantity"].as_u64().unwrap())
        .collect();
    assert_eq!(qty.iter().sum::<u64>(), 3);
    assert!(qty.contains(&2) && qty.contains(&1));
    h.get_by_label("Quantity");
    // two plates in the same place overlap by the whole plate: 80 x 60 x 6
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Interference")
        .click();
    settle(&mut h, "the check", |a| a.shell.overlaps.is_some());
    h.run_steps(3);
    let (checked, pairs) = h.state().shell.overlaps.clone().unwrap();
    assert_eq!(checked, 3);
    // one source of truth: the status line and the window say the same
    assert_eq!(
        h.state().shell.status,
        format!("{} pair(s) of components overlap", pairs.len())
    );
    // ... in the status line and in the window
    assert_eq!(
        h.query_all_by_label(&format!("{} pair(s) of components overlap", pairs.len()))
            .count(),
        2
    );
    let plates = pairs
        .iter()
        .find(|(a, b, _)| a.starts_with("plate") && b.starts_with("plate"))
        .expect("the plates overlap");
    assert!((plates.2 - 80.0 * 60.0 * 6.0).abs() < 1.0, "{plates:?}");
    h.get_by_label(&format!(
        "{} and {} overlap by {:.1} mm³",
        plates.0, plates.1, plates.2
    ))
    .click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.selected_component().map(|c| c.name.clone()),
        Some(plates.0.clone())
    );
    // moving the second plate away clears it
    call(
        &h,
        "assembly.move",
        json!({"occurrence": "plate:2", "position": [200, 0, 0]}),
    );
    settle(&mut h, "moved", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components[1].position[0] > 100.0)
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Interference")
        .click();
    settle(&mut h, "the new check", |a| {
        a.shell.overlaps.as_ref().is_some_and(|(_, p)| {
            p.iter()
                .all(|(x, y, _)| !(x.starts_with("plate") && y.starts_with("plate")))
        })
    });
}

const VIEW: (f64, f64) = (800.0, 600.0);

fn px(h: &Harness<'static, App>, p: [f64; 3]) -> (f64, f64) {
    let a = h.state().shell.active;
    let (x, y, _) = h.state().shell.docs[a]
        .camera
        .project(p, VIEW.0, VIEW.1)
        .unwrap();
    (x, y)
}

/// A plate held at the origin, a post set off to the side, and the camera looking down.
fn dragging_window() -> Harness<'static, App> {
    dragging_window_in("Top", [0.0, 0.0, 40.0])
}

/// The same, looking from `view`; `along` is a step in the direction the camera looks.
fn dragging_window_in(view: &str, along: [f64; 3]) -> Harness<'static, App> {
    let mut h = window();
    plate_and_post(&mut h);
    call(
        &h,
        "assembly.move",
        json!({"occurrence": "post:1", "position": [120, 30, 0]}),
    );
    settle(&mut h, "the post away", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components[1].position[0] > 100.0)
    });
    h.run_steps(3);
    h.state_mut().shell.run_command(view);
    h.run_steps(2);
    // (the camera glides to the new view; here it is there at once)
    let a = h.state().shell.active;
    h.state_mut().shell.finish_move_of(a);
    h.state_mut().shell.docs[a].camera.perspective = false;
    h.state_mut().shell.run_command("Fit");
    h.run_steps(3);
    h.state_mut().shell.finish_move_of(a);
    // looking straight down: a point and the one above it are in the same place in the picture
    let (x1, y1) = px(&h, [50.0, 30.0, 0.0]);
    let (x2, y2) = px(&h, [50.0 + along[0], 30.0 + along[1], along[2]]);
    assert!(
        (x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6,
        "the view is not square to the plane"
    );
    h
}

fn drag_idle(h: &mut Harness<'static, App>) {
    settle(h, "the session's answer", |a| {
        a.shell
            .drag
            .as_ref()
            .is_none_or(|d| !d.inflight && d.asked == Some(d.target))
    });
    h.run_steps(2);
}

#[test]
fn a_free_component_follows_the_pointer_in_the_plane_of_the_view() {
    let mut h = dragging_window();
    h.state_mut().shell.run_command("Drag");
    assert!(h.state().shell.drag_mode);
    let depth = h.state().shell.live.as_ref().unwrap().undo.len();
    // press on the post's top, at its middle
    let grab = [123.0, 33.0, 40.0];
    let (x0, y0) = px(&h, grab);
    assert!(h.state_mut().shell.drag_begin(x0, y0, VIEW));
    // the pointer moves 60 pixels to the left and 40 up
    h.state_mut().shell.drag_move(x0 - 60.0, y0 - 40.0, VIEW);
    drag_idle(&mut h);
    let d = h.state().shell.drag.as_ref().unwrap();
    // the place that was grabbed is under the pointer again: by the camera, independently of the code
    let moved = [0, 1, 2].map(|i| grab[i] + d.target[i] - d.start[i]);
    let (xa, ya) = px(&h, moved);
    assert!(
        (xa - (x0 - 60.0)).abs() < 1e-6 && (ya - (y0 - 40.0)).abs() < 1e-6,
        "({xa}, {ya})"
    );
    // it moved in the plane square to the view (a top view: height unchanged), and left of where it was
    assert!((d.target[2] - d.start[2]).abs() < 1e-6 && d.target[0] < d.start[0]);
    // the picture shows it there; the real assembly has not moved and no step was made
    assert!(
        h.state().shell.docs[h.state().shell.active]
            .preview
            .is_some()
    );
    assert!((info(&h).components[1].position[0] - 120.0).abs() < 1e-6);
    assert_eq!(h.state().shell.live.as_ref().unwrap().undo.len(), depth);
    // let go: one step, to the place
    let want = d.target;
    h.state_mut().shell.drag_end();
    settle(&mut h, "moved", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| (i.components[1].position[0] - want[0]).abs() < 1e-6)
    });
    assert_eq!(h.state().shell.live.as_ref().unwrap().undo.len(), depth + 1);
    assert!(
        h.state().shell.docs[h.state().shell.active]
            .preview
            .is_none()
    );
}

#[test]
fn a_component_stops_at_the_one_in_its_way_and_a_grounded_one_cannot_be_pulled() {
    let mut h = dragging_window();
    h.state_mut().shell.run_command("Drag");
    let grab = [123.0, 33.0, 40.0];
    let (x0, y0) = px(&h, grab);
    assert!(h.state_mut().shell.drag_begin(x0, y0, VIEW));
    // pull it towards and into the plate, in steps: the plate is 80 long, so the post (6 wide)
    // can come as near as its left side touching x = 80
    let mut blocked_seen = false;
    for step in 1..=8 {
        let to = px(&h, [123.0 - 15.0 * f64::from(step), 33.0, 40.0]);
        h.state_mut().shell.drag_move(to.0, to.1, VIEW);
        drag_idle(&mut h);
        blocked_seen |= h.state().shell.drag.as_ref().unwrap().blocked.is_some();
    }
    assert!(blocked_seen, "it ran into the plate");
    let d = h.state().shell.drag.as_ref().unwrap();
    assert_eq!(d.blocked.as_deref(), Some("plate:1"));
    h.state_mut().shell.drag_end();
    settle(&mut h, "moved", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components[1].position[0] < 119.0)
    });
    // it is where it was last free: touching the plate or short of it, never inside
    let x = info(&h).components[1].position[0];
    assert!((80.0 - 1e-6..119.0).contains(&x), "{x}");
    let overlaps = call(&h, "assembly.interference", json!({}));
    assert!(
        overlaps["overlaps"].as_array().unwrap().is_empty(),
        "{overlaps}"
    );
    assert!(
        h.state().shell.status.contains("plate:1"),
        "{}",
        h.state().shell.status
    );
    // the plate is grounded: it cannot be taken
    let (xp, yp) = px(&h, [40.0, 30.0, 6.0]);
    assert!(!h.state_mut().shell.drag_begin(xp, yp, VIEW));
    assert!(
        h.state().shell.status.contains("grounded"),
        "{}",
        h.state().shell.status
    );
    // nothing under the pointer: nothing taken
    let (xn, yn) = px(&h, [300.0, 300.0, 0.0]);
    assert!(!h.state_mut().shell.drag_begin(xn, yn, VIEW));
    // Escape ends the mode
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.drag_mode);
}

#[test]
fn the_pointer_in_the_view_drags_a_component_and_does_not_turn_the_camera_meanwhile() {
    let mut h = dragging_window();
    h.state_mut().shell.run_command("Drag");
    let rect = h.get_by_label("3D view").rect();
    let (w, hgt) = (f64::from(rect.width()), f64::from(rect.height()));
    let a = h.state().shell.active;
    // the whole assembly is in the picture, whatever shape the picture has
    let bounds = h.state().shell.docs[a].bounds.unwrap();
    h.state_mut().shell.docs[a].camera.fit(bounds, w / hgt, 1.3);
    let at = |h: &Harness<'static, App>, p: [f64; 3]| {
        let (x, y, _) = h.state().shell.docs[a].camera.project(p, w, hgt).unwrap();
        egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
    };
    let camera_before = format!("{:?}", h.state().shell.docs[a].camera);
    let grab = at(&h, [123.0, 33.0, 40.0]);
    h.hover_at(grab);
    h.run_steps(2);
    h.drag_at(grab);
    h.step();
    for k in 1..=4 {
        let p = at(&h, [123.0 - 5.0 * f64::from(k), 33.0, 40.0]);
        h.hover_at(p);
        h.run_steps(2);
        settle(&mut h, "an answer", |s| {
            s.shell.drag.as_ref().is_none_or(|d| !d.inflight)
        });
    }
    assert!(h.state().shell.drag.is_some(), "the component is held");
    let end = at(&h, [103.0, 33.0, 40.0]);
    h.drop_at(end);
    h.run_steps(3);
    assert!(h.state().shell.drag.is_none());
    settle(&mut h, "moved", |s| {
        s.shell.docs[s.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components[1].position[0] < 110.0)
    });
    let x = info(&h).components[1].position[0];
    assert!(
        (x - 100.0).abs() < 2.0,
        "dragged 20 to the left from 120: {x}"
    );
    assert_eq!(
        format!("{:?}", h.state().shell.docs[a].camera),
        camera_before,
        "the camera did not turn"
    );
}

#[test]
fn a_component_held_by_a_constraint_goes_back_where_the_constraint_puts_it() {
    // seen from the front: pulling the post up lifts it off the plate, which the mate does not allow
    let mut h = dragging_window_in("Front", [0.0, 100.0, 0.0]);
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate",
        "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
        "b": {"occurrence": "post:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    settle(&mut h, "the mate", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    h.run_steps(3);
    let held = info(&h).components[1].position;
    h.state_mut().shell.run_command("Drag");
    let grab = [held[0] + 3.0, held[1] + 3.0, held[2] + 40.0];
    let (x0, y0) = px(&h, grab);
    assert!(h.state_mut().shell.drag_begin(x0, y0, VIEW));
    h.state_mut().shell.drag_move(x0, y0 - 150.0, VIEW);
    drag_idle(&mut h);
    assert!(
        h.state().shell.drag.as_ref().unwrap().target[2] > held[2] + 10.0,
        "the pointer asks for it up"
    );
    h.state_mut().shell.drag_end();
    h.run_steps(5);
    std::thread::sleep(Duration::from_millis(250));
    h.run_steps(5);
    let after = info(&h).components[1].position;
    assert!(
        (after[2] - held[2]).abs() < 1e-6,
        "back on the plate: {after:?} {held:?}"
    );
    assert!((after[0] - held[0]).abs() < 1e-6 && (after[1] - held[1]).abs() < 1e-6);
}

#[test]
fn a_second_constraint_that_contradicts_the_first_is_reported_by_the_solver_in_the_window() {
    let mut h = window();
    plate_and_post(&mut h);
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate",
        "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
        "b": {"occurrence": "post:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    settle(&mut h, "the mate", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Mate")
        .click();
    h.run_steps(3);
    let ka = select_face_at(&mut h, "plate:1", 6.0);
    use_selected(&mut h, "First face or edge (stays)");
    let kb = select_face_at(&mut h, "post:1", 6.0);
    use_selected(&mut h, "Second face or edge (moves)");
    let _ = (ka, kb);
    type_into(&mut h, "Distance between the faces (mm)", "10");
    settled_preview(&mut h);
    let d = h.state().shell.dialog.as_ref().unwrap();
    eprintln!("CONTRA error {:?}", d.error);
    assert!(d.error.is_some(), "the solver cannot hold both");
}

#[test]
fn one_long_pull_does_not_jump_over_the_component_in_the_way() {
    let mut h = dragging_window();
    h.state_mut().shell.run_command("Drag");
    let grab = [123.0, 33.0, 40.0];
    let (x0, y0) = px(&h, grab);
    assert!(h.state_mut().shell.drag_begin(x0, y0, VIEW));
    // from the right of the plate to far on its left in one move of the pointer
    let to = px(&h, [-60.0, 33.0, 40.0]);
    h.state_mut().shell.drag_move(to.0, to.1, VIEW);
    drag_idle(&mut h);
    let d = h.state().shell.drag.as_ref().unwrap();
    assert_eq!(d.blocked.as_deref(), Some("plate:1"));
    assert!(
        d.last_good[0] >= 80.0 - 1e-6,
        "stopped at the plate, not beyond it: {:?}",
        d.last_good
    );
    assert!(
        d.last_good[0] < 120.0,
        "and moved towards it: {:?}",
        d.last_good
    );
}

#[test]
fn the_freedom_badge_says_what_the_solver_found_in_the_colour_it_deserves() {
    use sf_bridge::{AssemblyInfo, AssemblyReport};
    let info = |ok: bool, dof: Option<i64>, message: &str| AssemblyInfo {
        report: AssemblyReport {
            ok,
            dof,
            message: message.into(),
            ..AssemblyReport::default()
        },
        ..AssemblyInfo::default()
    };
    let (t, c) = sf_gui::assemblyui::freedom(&info(true, Some(0), "x"));
    assert_eq!(
        (t.as_str(), c),
        ("Fully constrained", egui::Color32::from_rgb(60, 170, 90))
    );
    let (t, c) = sf_gui::assemblyui::freedom(&info(true, Some(3), "x"));
    assert_eq!(
        (t.as_str(), c),
        (
            "3 degrees of freedom",
            egui::Color32::from_rgb(220, 160, 40)
        )
    );
    let (t, c) = sf_gui::assemblyui::freedom(&info(true, Some(1), "x"));
    assert_eq!(t, "1 degrees of freedom");
    assert_ne!(
        c,
        egui::Color32::from_rgb(60, 170, 90),
        "one left is not fully constrained"
    );
    let (t, c) = sf_gui::assemblyui::freedom(&info(false, Some(0), "A constraint fights another"));
    assert_eq!(
        (t.as_str(), c),
        (
            "A constraint fights another",
            egui::Color32::from_rgb(220, 70, 60)
        )
    );
    let (t, _) = sf_gui::assemblyui::freedom(&info(false, None, ""));
    assert_eq!(t, "The assembly has a problem");
    let (t, c) = sf_gui::assemblyui::freedom(&info(true, None, "2 component(s)"));
    assert_eq!((t.as_str(), c), ("2 component(s)", egui::Color32::GRAY));
}

#[test]
fn the_parts_list_fills_material_and_mass_from_the_part() {
    let mut h = window();
    place(&mut h, "plate.sforge");
    wait_components(&mut h, 1);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Bill of Materials")
        .click();
    settle(&mut h, "the list", |a| a.shell.bom.is_some());
    h.run_steps(3);
    let rows = h.state().shell.bom.clone().unwrap();
    // 80 x 60 x 6 mm = 28.8 cm3, and the stand-in material weighs 1 g per cm3
    let mass = rows[0]["mass_g"].as_f64().expect("a mass");
    assert!((mass - 28.8).abs() < 1e-6, "{mass}");
    let material = rows[0]["material"].as_str().unwrap_or("").to_owned();
    assert!(!material.is_empty(), "{:?}", rows[0]);
    h.get_by_label("28.8");
    h.get_by_label(&material);
}

#[test]
fn the_status_bar_does_not_keep_the_name_of_a_command_read_in_the_background() {
    let mut h = window();
    place(&mut h, "plate.sforge");
    wait_components(&mut h, 1);
    call(
        &h,
        "document.save",
        json!({"path": "status_asm.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"discard": true}));
    // opened from the file, as the first assembly of a run: the assembly panel reads its exploded
    // views (explode.list) by itself, after the answer to the opening
    h.state_mut().shell.explo.loaded = false;
    h.state_mut().shell.open_path("status_asm.sforge");
    settle(&mut h, "the opened assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.assembly.is_some() && d.path.is_some())
    });
    h.run_steps(5);
    let t = Instant::now();
    while h.state().shell.status.ends_with("...") && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(5);
    let said = h.state().shell.status.clone();
    assert!(
        !said.contains("explode.list") && !said.ends_with("..."),
        "the status bar says: {said}"
    );
}

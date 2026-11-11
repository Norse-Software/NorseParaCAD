#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The constraints of F13.8b in the window, used as a person uses them: the ribbon button, two
//! faces picked in the view and taken with *Use the selected face or edge*, a value typed, the
//! preview, OK; the Drive dialog with Play and a collision stop; the constraints that fight shown
//! and one left out. Every expected position is worked out here from the sizes of the parts.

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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

/// A window on a session with a plate (80 x 60 x 6), a block (10 cube), a pin (radius 4, 40 tall)
/// and a lever (60 x 10 x 5, hole of radius 4 at 5, 5) saved as parts, and an empty assembly.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-asmmore-gui-{}-{n}", std::process::id()));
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
    let parts: [(&str, Value, Vec<Value>); 4] = [
        (
            "plate",
            json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
            vec![],
        ),
        (
            "block",
            json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
            vec![],
        ),
        ("pin", json!({"kind": "cylinder", "a": 4, "b": 40}), vec![]),
        (
            "lever",
            json!({"kind": "box", "a": 60, "b": 10, "c": 5}),
            vec![
                json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]}),
            ],
        ),
    ];
    for (name, first, more) in parts {
        let d = call(&h, "part.new", json!({}))["doc"].clone();
        let mut a = first.clone();
        a["doc"] = d.clone();
        call(&h, "feature.add_primitive", a);
        for m in more {
            let mut a = m.clone();
            a["doc"] = d.clone();
            call(&h, "feature.add_primitive", a);
        }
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
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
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

fn wait_info(
    h: &mut Harness<'static, App>,
    what: &str,
    ok: impl Fn(&sf_bridge::AssemblyInfo) -> bool,
) {
    settle(h, what, |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(&ok)
    });
    h.run_steps(3);
}

fn place(h: &mut Harness<'static, App>, file: &str, at: [f64; 3]) {
    call(h, "assembly.place", json!({"path": file, "position": at}));
}

fn bodies(h: &mut Harness<'static, App>, n: usize) {
    wait_info(h, "the components", |i| i.components.len() == n);
    settle(h, "the bodies", |a| {
        a.shell.docs[a.shell.active].bodies.len() == n
    });
}

fn body_named<'a>(h: &'a Harness<'static, App>, name: &str) -> &'a sf_viewport::Body {
    let d = &h.state().shell.docs[h.state().shell.active];
    d.bodies
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no body {name}"))
}

/// Select the face of a component whose every node passes `on`.
fn select_face(h: &mut Harness<'static, App>, name: &str, on: impl Fn([f64; 3]) -> bool) -> u32 {
    let (id, k) = {
        let b = body_named(h, name);
        let k = b
            .faces
            .iter()
            .position(|f| {
                f.as_ref()
                    .is_some_and(|m| m.positions.chunks(3).all(|p| on([p[0], p[1], p[2]])))
            })
            .unwrap_or_else(|| panic!("no such face of {name}"));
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

fn button(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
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

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
}

fn preview_low(h: &Harness<'static, App>, name: &str) -> [f64; 3] {
    let moved = h.state().shell.docs[h.state().shell.active]
        .preview
        .as_ref()
        .expect("a preview");
    let b = moved.iter().find(|b| b.name == name).unwrap();
    sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap().0
}

fn assembly_tab(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
}

// ------------------------------------------------------------------ the dialogs

#[test]
fn a_distance_is_made_from_two_picked_faces_and_a_range_can_be_typed() {
    let mut h = window();
    place(&mut h, "plate.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "block.sforge", [30.0, 20.0, 50.0]);
    bodies(&mut h, 2);
    assembly_tab(&mut h);
    button(&mut h, "Distance");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().spec.button,
        "Distance"
    );
    // the plate's top (z = 6) and the block's bottom
    select_face(&mut h, "plate:1", |p| near(p[2], 6.0));
    use_selected(&mut h, "First face or edge (stays)");
    select_face(&mut h, "block:1", |p| near(p[2], 50.0));
    use_selected(&mut h, "Second face or edge (moves)");
    type_into(&mut h, "Distance (mm)", "12");
    settled_preview(&mut h);
    // the preview has the block 12 above the top; the assembly has it where it was
    assert!(
        near(preview_low(&h, "block:1")[2], 18.0),
        "{:?}",
        preview_low(&h, "block:1")
    );
    assert_eq!(info(&h).constraints.len(), 0);
    // a range from 2 to 8: from 50 it comes down to the most, 6 + 8
    type_into(&mut h, "Least distance (blank: exact)", "2");
    type_into(&mut h, "Most distance (blank: exact)", "8");
    settled_preview(&mut h);
    assert!(
        near(preview_low(&h, "block:1")[2], 14.0),
        "{:?}",
        preview_low(&h, "block:1")
    );
    button(&mut h, "OK");
    wait_info(&mut h, "the distance", |i| i.constraints.len() == 1);
    let i = info(&h);
    assert_eq!(i.constraints[0].kind, "distance");
    assert!(
        near(i.components[1].position[2], 14.0),
        "{:?}",
        i.components[1].position
    );
    // the list shows it with its offset and a Drive button
    h.get_by_label("Distance:1: plate:1 to block:1");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Drive Distance:1");
}

#[test]
fn parallel_and_perpendicular_from_the_dialog_match_the_agents_command() {
    for (button_label, kind, dof) in [
        ("Parallel", "parallel", 4),
        ("Perpendicular", "perpendicular", 5),
    ] {
        let mut h = window();
        place(&mut h, "plate.sforge", [0.0, 0.0, 0.0]);
        place(&mut h, "block.sforge", [30.0, 20.0, 50.0]);
        bodies(&mut h, 2);
        call(
            &h,
            "assembly.move",
            json!({"occurrence": "block:1", "position": [30, 20, 50], "rotate": {"axis": [1, 0, 0], "angle_deg": 20}}),
        );
        settle(&mut h, "tilted", |a| {
            a.shell.docs[a.shell.active].bodies.iter().any(|b| {
                b.name == "block:1"
                    && sf_viewport::bounds_of(std::slice::from_ref(b))
                        .is_some_and(|(lo, hi)| hi[2] - lo[2] > 10.5)
            })
        });
        assembly_tab(&mut h);
        button(&mut h, button_label);
        let ka = select_face(&mut h, "plate:1", |p| near(p[2], 6.0));
        use_selected(&mut h, "First face or edge (stays)");
        // the block's face at its own x = 10, which the turn about x leaves at x = 40
        let kb = select_face(&mut h, "block:1", |p| near(p[0], 40.0));
        use_selected(&mut h, "Second face or edge (moves)");
        settled_preview(&mut h);
        button(&mut h, "OK");
        wait_info(&mut h, "the constraint", |i| i.constraints.len() == 1);
        let ours = info(&h);
        assert_eq!(ours.constraints[0].kind, kind);
        assert_eq!(ours.report.dof, Some(dof), "{button_label}");
        let second = call(&h, "assembly.new", json!({}))["doc"]
            .as_str()
            .unwrap()
            .to_owned();
        call(
            &h,
            "assembly.place",
            json!({"doc": second, "path": "plate.sforge"}),
        );
        call(
            &h,
            "assembly.place",
            json!({"doc": second, "path": "block.sforge", "position": [30, 20, 50]}),
        );
        call(
            &h,
            "assembly.move",
            json!({"doc": second, "occurrence": "block:1", "position": [30, 20, 50], "rotate": {"axis": [1, 0, 0], "angle_deg": 20}}),
        );
        let theirs = call(
            &h,
            "assembly.constrain",
            json!({"doc": second, "kind": kind,
                   "a": {"occurrence": "plate:1", "face": {"index": ka}},
                   "b": {"occurrence": "block:1", "face": {"index": kb}}}),
        );
        for k in 0..3 {
            let p = theirs["occurrences"][1]["placement"]["position"][k]
                .as_f64()
                .unwrap();
            assert!(
                near(ours.components[1].position[k], p),
                "{button_label}: {k}"
            );
        }
    }
}

#[test]
fn symmetric_takes_a_third_face_and_puts_the_block_in_the_mirror() {
    let mut h = window();
    place(&mut h, "plate.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "block.sforge", [90.0, 0.0, 0.0]);
    place(&mut h, "block.sforge", [-40.0, 7.0, 3.0]);
    bodies(&mut h, 3);
    call(&h, "assembly.ground", json!({"occurrence": "block:1"}));
    wait_info(&mut h, "grounded", |i| i.components[1].grounded);
    assembly_tab(&mut h);
    button(&mut h, "Symmetric");
    // block:1's right face (x = 100) mirrored in the plate's right face (x = 80) is x = 60
    // facing -x: block:2's left face goes there, so it spans 60 .. 70
    select_face(&mut h, "block:1", |p| near(p[0], 100.0));
    use_selected(&mut h, "First face or edge (stays)");
    select_face(&mut h, "block:2", |p| near(p[0], -40.0));
    use_selected(&mut h, "Second face or edge (moves)");
    h.get_by_label("Choose: Symmetry plane (a flat face).");
    select_face(&mut h, "plate:1", |p| near(p[0], 80.0));
    use_selected(&mut h, "Symmetry plane (a flat face)");
    settled_preview(&mut h);
    assert!(
        near(preview_low(&h, "block:2")[0], 60.0),
        "{:?}",
        preview_low(&h, "block:2")
    );
    button(&mut h, "OK");
    wait_info(&mut h, "symmetric", |i| i.constraints.len() == 1);
    assert_eq!(info(&h).constraints[0].kind, "symmetric");
    assert!(near(info(&h).components[2].position[0], 60.0));
}

/// Two grounded pins 80 apart with a lever turning on each (revolute joints by command).
fn two_levers(h: &mut Harness<'static, App>) {
    place(h, "pin.sforge", [0.0, 0.0, 0.0]);
    place(h, "pin.sforge", [80.0, 0.0, 0.0]);
    place(h, "lever.sforge", [-5.0, -5.0, 10.0]);
    place(h, "lever.sforge", [75.0, -5.0, 25.0]);
    bodies(h, 4);
    call(h, "assembly.ground", json!({"occurrence": "pin:2"}));
    for (name, pin, lever) in [
        ("Hinge", "pin:1", "lever:1"),
        ("Hinge2", "pin:2", "lever:2"),
    ] {
        call(
            h,
            "assembly.joint",
            json!({"kind": "revolute", "name": name,
                   "a": {"occurrence": pin, "face": {"where": {"type": "cylinder"}}},
                   "b": {"occurrence": lever, "face": {"where": {"type": "cylinder"}}}}),
        );
    }
    wait_info(h, "the joints", |i| i.joints.len() == 2);
}

/// Which way a lever points about +z, degrees, from its body in the view: from the middle of its
/// hole to the far end of the box.
fn lever_angle_of(b: &sf_viewport::Body, hole: [f64; 2]) -> f64 {
    let mut far = (0.0, [0.0; 2]);
    for f in b.faces.iter().flatten() {
        for p in f.positions.chunks(3) {
            let d = (p[0] - hole[0]).hypot(p[1] - hole[1]);
            if d > far.0 {
                far = (d, [p[0], p[1]]);
            }
        }
    }
    // the far corners are 5 either side of the centre line; their middle is on it
    let mut sum = [0.0; 2];
    let mut n = 0.0;
    for f in b.faces.iter().flatten() {
        for p in f.positions.chunks(3) {
            let d = (p[0] - hole[0]).hypot(p[1] - hole[1]);
            if (d - far.0).abs() < 1e-3 {
                sum[0] += p[0];
                sum[1] += p[1];
                n += 1.0;
            }
        }
    }
    (sum[1] / n - hole[1])
        .atan2(sum[0] / n - hole[0])
        .to_degrees()
}

#[test]
fn a_gear_made_in_its_dialog_turns_the_second_lever_by_the_ratio() {
    let mut h = window();
    two_levers(&mut h);
    let a0 = lever_angle_of(body_named(&h, "lever:1"), [0.0, 0.0]);
    let b0 = lever_angle_of(body_named(&h, "lever:2"), [80.0, 0.0]);
    assembly_tab(&mut h);
    button(&mut h, "Gear");
    // the holes: every node 4 from the pin's axis
    select_face(&mut h, "lever:1", |p| near(p[0].hypot(p[1]), 4.0));
    use_selected(&mut h, "First round face (drives)");
    select_face(&mut h, "lever:2", |p| near((p[0] - 80.0).hypot(p[1]), 4.0));
    use_selected(&mut h, "Second round face (turns)");
    type_into(&mut h, "Ratio", "2");
    settled_preview(&mut h);
    button(&mut h, "OK");
    wait_info(&mut h, "the gear", |i| {
        i.constraints.iter().any(|c| c.kind == "gear")
    });
    assert_eq!(info(&h).report.dof, Some(1));
    // the first lever turned 35 degrees: the second turns 70 the same way
    call(
        &h,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 35}),
    );
    wait_info(&mut h, "driven", |i| {
        i.joints
            .iter()
            .any(|j| j.name == "Hinge" && near(j.value, 35.0))
    });
    settle(&mut h, "the bodies moved", |a| {
        a.shell.docs[a.shell.active]
            .bodies
            .iter()
            .any(|b| b.name == "lever:1" && (lever_angle_of(b, [0.0, 0.0]) - a0).abs() > 1.0)
    });
    let ta = lever_angle_of(body_named(&h, "lever:1"), [0.0, 0.0]) - a0;
    let tb = lever_angle_of(body_named(&h, "lever:2"), [80.0, 0.0]) - b0;
    assert!((ta.abs() - 35.0).abs() < 0.5, "{ta}");
    assert!((tb - 2.0 * ta).abs() < 1.0, "{ta} {tb}");
}

// ------------------------------------------------------------------ driving

/// The plate and the block 20 to its right (x 100 .. 110), held by a distance between their
/// facing sides.
fn gap(h: &mut Harness<'static, App>) {
    place(h, "plate.sforge", [0.0, 0.0, 0.0]);
    place(h, "block.sforge", [100.0, 0.0, 0.0]);
    bodies(h, 2);
    call(
        h,
        "assembly.constrain",
        json!({"kind": "distance", "offset": 20, "name": "Gap",
               "a": {"occurrence": "plate:1", "face": {"where": {"facing": "right"}}},
               "b": {"occurrence": "block:1", "face": {"where": {"facing": "left"}}}}),
    );
    wait_info(h, "the gap", |i| i.constraints.len() == 1);
}

fn drive_win<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::asmdrive::DriveWin {
    h.state()
        .shell
        .asm_more
        .drive
        .as_ref()
        .expect("the Drive window")
}

#[test]
fn drive_plays_the_distance_and_stops_where_the_block_meets_the_plate() {
    let mut h = window();
    gap(&mut h);
    let depth = h.state().shell.live.as_ref().unwrap().undo.len();
    // the Drive button of the constraint's row opens the dialog on it
    button(&mut h, "Drive Gap");
    assert_eq!(
        drive_win(&h).target,
        Some(sf_gui::asmdrive::Target::Constraint("Gap".into()))
    );
    type_into(&mut h, "Start", "20");
    type_into(&mut h, "End", "-10");
    type_into(&mut h, "Steps", "30");
    assert!(
        drive_win(&h).collision,
        "collision detection is on to begin with"
    );
    button(&mut h, "Play");
    settle(&mut h, "the play", |a| {
        a.shell
            .asm_more
            .drive
            .as_ref()
            .is_some_and(|w| w.queue.is_empty() && !w.inflight)
    });
    h.run_steps(3);
    // 20 .. 0 were shown (21 steps); at -1 the block would be 1 into the plate, whose height
    // is 6: 1 x 10 x 6
    assert_eq!(drive_win(&h).shown, 21);
    let note = drive_win(&h).note.clone();
    assert!(note.starts_with("Stopped at -1"), "{note}");
    assert!(
        note.contains("plate:1") && note.contains("block:1") && note.contains("(60.0"),
        "{note}"
    );
    h.get_by_label(note.as_str());
    // the view shows the last step that was free: the block touching the plate's side
    assert!(
        near(preview_low(&h, "block:1")[0], 80.0),
        "{:?}",
        preview_low(&h, "block:1")
    );
    // playing changed nothing
    assert_eq!(h.state().shell.live.as_ref().unwrap().undo.len(), depth);
    assert_eq!(info(&h).constraints[0].offset, "20");
    // OK drives it for real; it stops in the same place and says so
    button(&mut h, "OK");
    wait_info(&mut h, "kept", |i| i.constraints[0].offset == "0");
    assert!(near(info(&h).components[1].position[0], 80.0));
    settle(&mut h, "the answer", |a| {
        a.shell.asm_more.drive.as_ref().is_some_and(|w| !w.pending)
    });
    assert!(drive_win(&h).note.starts_with("Stopped at -1"));
    // without collision detection Play goes all the way and Cancel leaves it as it is
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Collision detection")
        .click();
    h.run_steps(2);
    type_into(&mut h, "Start", "0");
    type_into(&mut h, "End", "-5");
    type_into(&mut h, "Steps", "5");
    button(&mut h, "Play");
    settle(&mut h, "the play", |a| {
        a.shell
            .asm_more
            .drive
            .as_ref()
            .is_some_and(|w| w.queue.is_empty() && !w.inflight)
    });
    h.run_steps(3);
    assert!(
        near(preview_low(&h, "block:1")[0], 75.0),
        "{:?}",
        preview_low(&h, "block:1")
    );
    button(&mut h, "Cancel");
    assert!(h.state().shell.asm_more.drive.is_none());
    assert!(
        h.state().shell.docs[h.state().shell.active]
            .preview
            .is_none()
    );
    assert_eq!(info(&h).constraints[0].offset, "0");
}

#[test]
fn the_contact_set_is_ticked_in_the_drive_dialog() {
    let mut h = window();
    gap(&mut h);
    assembly_tab(&mut h);
    button(&mut h, "Drive");
    settle(&mut h, "the components", |a| {
        a.shell.asm_more.contact.len() == 2
    });
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Contact set only")
        .click();
    h.run_steps(3);
    for n in ["plate:1", "block:1"] {
        h.get_by_role_and_label(
            egui::accesskit::Role::CheckBox,
            &format!("{n} in the contact set"),
        )
        .click();
        h.run_steps(2);
        settle(&mut h, "in the set", |a| {
            a.shell.asm_more.contact.iter().any(|c| c.0 == n && c.1)
        });
    }
    let set = call(&h, "assembly.info", json!({}));
    assert!(
        set["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["contact_set"] == true)
    );
    type_into(&mut h, "Start", "20");
    type_into(&mut h, "End", "-4");
    type_into(&mut h, "Steps", "6");
    button(&mut h, "Play");
    settle(&mut h, "the play", |a| {
        a.shell
            .asm_more
            .drive
            .as_ref()
            .is_some_and(|w| w.queue.is_empty() && !w.inflight)
    });
    h.run_steps(3);
    // steps of 4: 20, 16 .. 0 shown, -4 is 4 into the plate: 4 x 10 x 6
    let note = drive_win(&h).note.clone();
    assert!(
        note.starts_with("Stopped at -4") && note.contains("(240.0"),
        "{note}"
    );
}

// ------------------------------------------------------------------ fighting constraints

#[test]
fn the_constraints_that_fight_are_shown_and_one_is_left_out() {
    let mut h = window();
    place(&mut h, "plate.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "block.sforge", [10.0, 10.0, 30.0]);
    bodies(&mut h, 2);
    for (name, offset) in [("Low", 0), ("High", 5)] {
        let r = h.state().shell.live.as_ref().unwrap().host.call_as(
            "agent",
            "assembly.constrain",
            json!({"kind": "mate", "name": name, "offset": offset,
                   "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
                   "b": {"occurrence": "block:1", "face": {"where": {"facing": "bottom"}}}}),
        );
        assert_eq!(r["ok"], true, "{r}");
    }
    wait_info(&mut h, "both", |i| i.constraints.len() == 2);
    button(&mut h, "Show conflicts");
    settle(&mut h, "the answer", |a| {
        a.shell.asm_more.conflicts.is_some()
    });
    h.run_steps(3);
    // in the panel (and the status line)
    assert!(
        h.query_all_by_label("These fight each other; remove or change one of: Low, High.")
            .count()
            >= 1
    );
    button(&mut h, "Leave out High");
    wait_info(&mut h, "left out", |i| i.constraints[1].suppressed);
    let i = info(&h);
    assert!(i.report.ok, "{:?}", i.report);
    assert!(near(i.components[1].position[2], 6.0));
    // nothing fights now: the button is gone
    assert!(
        h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Show conflicts")
            .next()
            .is_none()
    );
}

// ------------------------------------------------------------------ sub-assemblies

/// Save the assembly in front as `file` and close it, so it can be placed in another.
fn save_sub(h: &mut Harness<'static, App>, file: &str) {
    let doc = call(h, "document.info", json!({}))["doc"].clone();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": file, "overwrite": true}),
    );
    call(h, "document.close", json!({"doc": doc, "discard": true}));
}

fn new_assembly_in_front(h: &mut Harness<'static, App>) {
    let id = call(h, "assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    settle(h, "the new assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.as_deref() == Some(id.as_str()))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.id.as_deref() == Some(id.as_str()))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
}

#[test]
fn a_flexible_copy_of_a_sub_assembly_is_posed_from_its_dialog() {
    let mut h = window();
    // the hinge: a pin and a lever on a revolute joint, saved as an assembly of its own
    place(&mut h, "pin.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "lever.sforge", [-5.0, -5.0, 10.0]);
    bodies(&mut h, 2);
    call(
        &h,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge",
               "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    );
    save_sub(&mut h, "hinge.sforge");
    new_assembly_in_front(&mut h);
    place(&mut h, "hinge.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "hinge.sforge", [0.0, 100.0, 0.0]);
    bodies(&mut h, 2);
    let span = |h: &Harness<'static, App>, n: &str| {
        let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(body_named(h, n))).unwrap();
        [hi[0] - lo[0], hi[1] - lo[1]]
    };
    assert!(near(span(&h, "hinge:2")[0], 60.0));
    // pick the second copy in the list, then Flexible
    h.get_by_label("hinge:2").click();
    h.run_steps(3);
    assembly_tab(&mut h);
    button(&mut h, "Flexible");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().spec.button,
        "Flexible"
    );
    type_into(&mut h, "Joint of the sub-assembly", "Hinge");
    type_into(&mut h, "Where it stands in this copy", "90");
    settled_preview(&mut h);
    button(&mut h, "OK");
    settle(&mut h, "the copy turned", |a| {
        a.shell.docs[a.shell.active].bodies.iter().any(|b| {
            b.name == "hinge:2"
                && sf_viewport::bounds_of(std::slice::from_ref(b))
                    .is_some_and(|(lo, hi)| (hi[1] - lo[1] - 60.0).abs() < 1e-4)
        })
    });
    // a quarter turn: this copy's lever runs along y; the other copy is as it was
    assert!(
        near(span(&h, "hinge:2")[0], 10.0),
        "{:?}",
        span(&h, "hinge:2")
    );
    assert!(
        near(span(&h, "hinge:1")[0], 60.0),
        "{:?}",
        span(&h, "hinge:1")
    );
}

#[test]
fn the_parts_list_is_shown_level_by_level_when_structured_is_ticked() {
    let mut h = window();
    place(&mut h, "block.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "block.sforge", [0.0, 0.0, 10.0]);
    bodies(&mut h, 2);
    save_sub(&mut h, "stack.sforge");
    new_assembly_in_front(&mut h);
    place(&mut h, "stack.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "stack.sforge", [30.0, 0.0, 0.0]);
    bodies(&mut h, 2);
    save_sub(&mut h, "pair.sforge");
    new_assembly_in_front(&mut h);
    place(&mut h, "plate.sforge", [0.0, 0.0, 0.0]);
    place(&mut h, "pair.sforge", [0.0, 0.0, 6.0]);
    bodies(&mut h, 2);
    assembly_tab(&mut h);
    button(&mut h, "Bill of Materials");
    settle(&mut h, "the parts list", |a| a.shell.bom.is_some());
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Structured")
        .click();
    settle(&mut h, "the levels", |a| {
        a.shell
            .asm_more
            .bom_levels
            .as_ref()
            .is_some_and(|l| !l.is_empty())
    });
    h.run_steps(3);
    // plate, pair, the pair's two stacks, each stack's two blocks
    // (the quantities are numbers too, so the top items are not looked for by their text)
    for item in ["    2.1", "        2.1.1"] {
        h.get_by_label(item);
    }
    h.get_by_label("pair");
    h.get_by_label("stack");
    let levels = h.state().shell.asm_more.bom_levels.clone().unwrap();
    assert_eq!(levels[2]["quantity"], 2);
    assert_eq!(levels[3]["part_number"], "block");
    assert_eq!(levels[3]["quantity"], 2);
}

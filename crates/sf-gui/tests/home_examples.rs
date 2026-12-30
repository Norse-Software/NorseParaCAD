#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The examples on the start screen: they are found, shown as cards with their pictures, a click
//! of the mouse opens a copy with no file (the original stays as it is, also read-only), the
//! hinge is written where the person says, the section is gone when the files are, and the
//! script that packs them into the AppImage packs what the program asks for.
//!
//! `SF_WRITE_EXAMPLES=1 cargo test -p sf-gui --test home_examples` draws the pictures again
//! with the program's own renderer.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

mod crisp_common;

use base64::Engine as _;
use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::examples::{HEADING, card_label};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_io::examples::{EXAMPLES, Example, PICTURE, dir, dir_beside};
use sf_mcp::gate::WriteLevel;
use sf_mcp::start_session;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-ex-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Every file of every example, with its bytes.
fn originals() -> Vec<(PathBuf, Vec<u8>)> {
    EXAMPLES
        .iter()
        .flat_map(|e| {
            std::iter::once(&e.main)
                .chain(e.parts)
                .map(move |f| root().join("examples").join(e.name).join(f))
        })
        .map(|p| {
            let b = std::fs::read(&p).unwrap();
            (p, b)
        })
        .collect()
}

fn example(name: &str) -> &'static Example {
    EXAMPLES.iter().find(|e| e.name == name).unwrap()
}

fn window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state_mut().shell.home = true;
    h.run_steps(4);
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

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn click_card(h: &mut Harness<'static, App>, name: &str) {
    let label = card_label(example(name));
    let at = h
        .get_by_role_and_label(Role::Button, &label)
        .rect()
        .center();
    click_at(h, at);
}

// ------------------------------------------------------------------ the pictures

#[test]
fn draw_the_pictures_again_when_asked_to() {
    if std::env::var_os("SF_WRITE_EXAMPLES").is_none() {
        return;
    }
    let h = start_session(Some(root()));
    for e in &EXAMPLES {
        let path = format!("examples/{}/{}", e.name, e.main);
        let doc = h.call_as("t", "document.open", json!({"path": path}))["result"]["doc"]
            .as_str()
            .unwrap()
            .to_owned();
        let command = if e.parts.is_empty() {
            "view.render"
        } else {
            "assembly.render"
        };
        let mut args = json!({"doc": doc, "width": 320, "height": 224});
        if e.parts.is_empty() {
            args["axes"] = json!(false);
            args["sketches"] = json!(false);
        }
        let r = h.call_as("t", command, args);
        assert_eq!(r["ok"], json!(true), "{}: {r}", e.name);
        let data = r["result"]["image"]["data_base64"].as_str().unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap();
        std::fs::write(root().join("examples").join(e.name).join(PICTURE), png).unwrap();
    }
}

#[test]
fn every_example_has_a_small_picture_that_shows_something() {
    let mut total = 0;
    for e in &EXAMPLES {
        let bytes = std::fs::read(root().join("examples").join(e.name).join(PICTURE)).unwrap();
        total += bytes.len();
        let p = eframe::icon_data::from_png_bytes(&bytes).unwrap();
        assert_eq!((p.width, p.height), (320, 224), "{}", e.name);
        let first = &p.rgba[0..4];
        let other = p.rgba.chunks(4).filter(|c| *c != first).count();
        assert!(other > 2000, "{}: {other} pixels differ", e.name);
    }
    assert!(total < 250_000, "{total} bytes of pictures");
}

// ------------------------------------------------------------------ finding them

#[test]
fn they_are_found_beside_the_program_in_an_appimage_and_in_the_source_tree() {
    // the source tree: this test program is in target/
    assert_eq!(
        dir().unwrap().canonicalize().unwrap(),
        root().join("examples")
    );
    // as in the AppImage: <app>/usr/bin/norseparacad and <app>/usr/share/norseparacad/examples
    let app = scratch("app");
    std::fs::create_dir_all(app.join("usr/bin")).unwrap();
    let program = app.join("usr/bin/norseparacad");
    assert_eq!(dir_beside(&program), None);
    let out = std::process::Command::new("bash")
        .arg(root().join("tools/pack-examples.sh"))
        .arg(&app)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let found = dir_beside(&program).unwrap();
    assert_eq!(
        found.canonicalize().unwrap(),
        app.join("usr/share/norseparacad/examples")
            .canonicalize()
            .unwrap()
    );
    // the script packs every file the program asks for, and each picture, and nothing else
    let mut want: Vec<String> = EXAMPLES
        .iter()
        .flat_map(|e| {
            std::iter::once(&e.main)
                .chain(e.parts)
                .chain([&PICTURE])
                .map(move |f| format!("{}/{f}", e.name))
        })
        .collect();
    let mut got = Vec::new();
    for d in std::fs::read_dir(&found).unwrap() {
        let d = d.unwrap();
        for f in std::fs::read_dir(d.path()).unwrap() {
            got.push(format!(
                "{}/{}",
                d.file_name().to_string_lossy(),
                f.unwrap().file_name().to_string_lossy()
            ));
        }
    }
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

// ------------------------------------------------------------------ the command, as an agent

fn call(h: &sf_core::host::SessionHost, name: &str, args: Value) -> Value {
    h.call_as("agent", name, args)
}

#[test]
fn an_agent_opens_copies_and_the_originals_are_never_written_to() {
    let project = scratch("agent");
    let h = start_session(Some(project.clone()));
    let before = originals();
    let list = call(&h, "example.list", json!({}));
    let list = list["result"]["examples"].as_array().unwrap().clone();
    let names: Vec<&str> = list.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["angle_bracket", "flange", "sheet_box", "hinge", "bracket"]
    );
    assert_eq!(list[3]["files"], json!(3));

    // a one-file example: no file yet, the size worked out by hand, saved where the copy says
    let r = call(&h, "example.open", json!({"name": "flange"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(r["result"]["path"], Value::Null);
    let doc = r["result"]["doc"].as_str().unwrap().to_owned();
    let info = call(&h, "document.info", json!({"doc": doc}));
    assert_eq!(info["result"]["path"], Value::Null, "{info}");
    let volume = |doc: &str| {
        let m = call(&h, "part.measure", json!({"doc": doc}));
        m["result"]["bodies"][0]["volume"].as_f64().unwrap()
    };
    let want = std::f64::consts::PI * (40.0 * 40.0 - 100.0 - 6.0 * 9.0) * 8.0;
    assert!((volume(&doc) - want).abs() < 1e-6 * want);
    // a save needs a path, so the original cannot be written by Save
    let r = call(&h, "document.save", json!({"doc": doc}));
    assert_eq!(r["error"]["code"], json!("no_path"), "{r}");
    // a change, undone; saved and opened again it is the same part
    call(
        &h,
        "part.set_material",
        json!({"doc": doc, "material": "x", "density": 2.0}),
    );
    assert_eq!(call(&h, "session.undo", json!({}))["ok"], json!(true));
    let r = call(&h, "document.save", json!({"doc": doc, "path": "mine"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = call(&h, "document.open", json!({"path": "mine.sforge"}));
    assert!((volume(r["result"]["doc"].as_str().unwrap()) - want).abs() < 1e-6 * want);

    // a copy that came from a file keeps its rules waiting, as an opened file does
    let r = call(&h, "example.open", json!({"name": "bracket"}));
    let doc = r["result"]["doc"].as_str().unwrap().to_owned();
    let s = call(&h, "script.status", json!({"doc": doc}));
    assert_eq!(s["result"]["documents"][0]["from_file"], json!(true), "{s}");
    assert_eq!(s["result"]["documents"][0]["may_run"], json!(false), "{s}");

    // the hinge needs a place
    let r = call(&h, "example.open", json!({"name": "hinge"}));
    assert_eq!(r["error"]["code"], json!("no_path"), "{r}");
    // an agent writes inside the project only, and never into the examples
    let outside = scratch("outside").join("h.sforge");
    let r = call(
        &h,
        "example.open",
        json!({"name": "hinge", "path": outside}),
    );
    assert_eq!(r["error"]["code"], json!("outside_project"), "{r}");
    let r = call(&h, "example.open", json!({"name": "nothing"}));
    assert_eq!(r["error"]["code"], json!("unknown_example"), "{r}");

    std::fs::create_dir_all(project.join("h")).unwrap();
    let r = call(
        &h,
        "example.open",
        json!({"name": "hinge", "path": "h/My hinge"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    for f in ["My hinge.sforge", "Base.sforge", "Arm.sforge"] {
        assert!(project.join("h").join(f).is_file(), "{f}");
    }
    let doc = r["result"]["doc"].as_str().unwrap().to_owned();
    let a = call(&h, "assembly.info", json!({"doc": doc}));
    assert_eq!(a["result"]["report"]["ok"], json!(true), "{a}");
    assert_eq!(a["result"]["report"]["dof"], json!(1), "{a}");
    assert_eq!(before, originals());
}

#[test]
fn a_copy_never_replaces_what_is_there_unless_told_and_writes_no_part_of_it_then() {
    let project = scratch("there");
    let h = start_session(Some(project.clone()));
    std::fs::write(project.join("Arm.sforge"), "my own arm").unwrap();
    let r = call(&h, "example.open", json!({"name": "hinge", "path": "h"}));
    assert_eq!(r["error"]["code"], json!("file_exists"), "{r}");
    assert!(!project.join("h.sforge").exists());
    assert!(
        !project.join("Base.sforge").exists(),
        "nothing is half copied"
    );
    assert_eq!(
        std::fs::read(project.join("Arm.sforge")).unwrap(),
        b"my own arm"
    );

    std::fs::write(project.join("f.sforge"), "old").unwrap();
    let r = call(&h, "example.open", json!({"name": "flange", "path": "f"}));
    assert_eq!(r["error"]["code"], json!("file_exists"), "{r}");
    assert_eq!(std::fs::read(project.join("f.sforge")).unwrap(), b"old");
    let r = call(
        &h,
        "example.open",
        json!({"name": "flange", "path": "f", "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(
        std::fs::read(project.join("f.sforge")).unwrap(),
        std::fs::read(root().join("examples/flange/Flange.sforge")).unwrap()
    );
}

/// A link at the place of the copy, pointing at an original: the link is replaced, not the file.
#[test]
fn a_link_to_an_original_is_replaced_not_followed() {
    let project = scratch("link");
    let h = start_session(Some(project.clone()));
    let original = root().join("examples/flange/Flange.sforge");
    let before = std::fs::read(&original).unwrap();
    std::os::unix::fs::symlink(&original, project.join("f.sforge")).unwrap();
    let r = call(
        &h,
        "example.open",
        json!({"name": "angle_bracket", "path": "f", "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(std::fs::read(&original).unwrap(), before);
    assert!(
        !std::fs::symlink_metadata(project.join("f.sforge"))
            .unwrap()
            .is_symlink()
    );
    // and the folder of the examples takes no copy
    let h = start_session(None);
    let into = root().join("examples/flange/again.sforge");
    let r = call(&h, "example.open", json!({"name": "flange", "path": into}));
    assert_eq!(r["error"]["code"], json!("invalid_input"), "{r}");
    assert!(!into.exists());
}

#[test]
fn a_read_only_original_gives_a_copy_that_can_be_saved() {
    use std::os::unix::fs::PermissionsExt as _;
    // the packed copy stands for a read-only AppImage
    let app = scratch("ro");
    let out = std::process::Command::new("bash")
        .arg(root().join("tools/pack-examples.sh"))
        .arg(&app)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let packed = app.join("usr/share/norseparacad/examples");
    let flange = packed.join("flange/Flange.sforge");
    std::fs::set_permissions(&flange, std::fs::Permissions::from_mode(0o444)).unwrap();
    let original = std::fs::read(&flange).unwrap();
    // a session of its own, told where to look by a program beside those files
    let project = scratch("ro-project");
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "read_only_child", "--ignored"])
        .env("SF_EXAMPLES_DIR", &packed)
        .env("SF_EXAMPLE_PROJECT", &project)
        .status()
        .unwrap();
    assert!(status.success());
    // the copy was changed and saved; the read-only original is as it was
    assert_eq!(std::fs::read(&flange).unwrap(), original);
    assert!(std::fs::metadata(&flange).unwrap().permissions().readonly());
    assert_ne!(std::fs::read(project.join("f.sforge")).unwrap(), original);
}

/// Run by the test above, in a process of its own (it reads SF_EXAMPLES_DIR).
#[test]
#[ignore = "run by a_read_only_original_gives_a_copy_that_can_be_saved"]
fn read_only_child() {
    let Some(project) = std::env::var_os("SF_EXAMPLE_PROJECT") else {
        return;
    };
    let h = start_session(Some(PathBuf::from(project)));
    let r = call(&h, "example.open", json!({"name": "flange", "path": "f"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let doc = r["result"]["doc"].as_str().unwrap().to_owned();
    let info = call(&h, "document.info", json!({"doc": doc}));
    assert_eq!(info["result"]["read_only"], json!(false), "{info}");
    call(
        &h,
        "part.set_material",
        json!({"doc": doc, "material": "x", "density": 2.0}),
    );
    let r = call(&h, "document.save", json!({"doc": doc}));
    assert_eq!(r["ok"], json!(true), "{r}");
}

/// With no files there is no section.
#[test]
fn the_section_is_not_shown_when_the_examples_are_not_there() {
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "missing_child", "--ignored"])
        .env("SF_EXAMPLES_DIR", scratch("empty"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[ignore = "run by the_section_is_not_shown_when_the_examples_are_not_there"]
fn missing_child() {
    if std::env::var_os("SF_EXAMPLES_DIR").is_none() {
        return;
    }
    assert_eq!(dir(), None);
    let h = window();
    h.get_by_label("Recent");
    assert!(h.query_by_label(HEADING).is_none());
    for e in &EXAMPLES {
        assert!(
            h.query_by_role_and_label(Role::Button, &card_label(e))
                .is_none()
        );
    }
}

// ------------------------------------------------------------------ with the mouse

#[test]
fn the_home_page_shows_a_card_for_each_example_and_a_click_opens_a_copy() {
    let mut h = window();
    h.get_by_label(HEADING);
    let mut at = Vec::new();
    for e in &EXAMPLES {
        let label = card_label(e);
        let n = h.get_by_role_and_label(Role::Button, &label);
        assert!(!n.accesskit_node().is_disabled(), "{}", e.name);
        at.push(n.rect());
    }
    // one row at this width, none on top of another, all inside the window
    for w in at.windows(2) {
        assert!(w[1].left() >= w[0].right() && (w[1].top() - w[0].top()).abs() < 0.5);
    }
    assert!(at[4].right() <= 1400.0 && at[0].left() >= 0.0);
    let before = originals();
    click_card(&mut h, "flange");
    settle(&mut h, "the copy", |a| {
        !a.shell.home && a.shell.docs.iter().any(|d| d.title == "Flange")
    });
    let d = h
        .state()
        .shell
        .docs
        .iter()
        .find(|d| d.title == "Flange")
        .unwrap();
    assert_eq!(d.path, None, "a copy with no file yet");
    assert!(h.state().shell.recent.is_empty());
    assert_eq!(before, originals());
}

#[test]
fn the_hinge_card_asks_where_and_writes_the_copy_there() {
    let folder = scratch("hinge");
    let mut h = window();
    h.state_mut().shell.last_folder = Some(folder.clone());
    click_card(&mut h, "hinge");
    let asking = h
        .state()
        .shell
        .examples
        .asking
        .as_ref()
        .expect("the dialog");
    assert_eq!(asking.1.dir(), folder);
    assert!(
        !folder.join("Base.sforge").exists(),
        "nothing before the choice"
    );
    // the button of the dialog
    // (the quick bar has a Save too: the dialog's is the lower one)
    let ok = h
        .get_all_by_role_and_label(Role::Button, "Save")
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap()
        .center();
    click_at(&mut h, ok);
    settle(&mut h, "the assembly", |a| {
        !a.shell.home && a.shell.docs.iter().any(|d| d.title == "Hinge.sforge")
    });
    for f in ["Hinge.sforge", "Base.sforge", "Arm.sforge"] {
        assert!(folder.join(f).is_file(), "{f}");
    }
    let main = folder.join("Hinge.sforge").display().to_string();
    assert_eq!(h.state().shell.recent, [main]);
    assert!(h.state().shell.examples.asking.is_none());
}

/// The pictures of the cards, to be looked at by eye (`SF_HOME_SHOTS` names a folder).
#[test]
fn picture_of_the_cards_when_asked_for() {
    let Some(to) = std::env::var_os("SF_HOME_SHOTS") else {
        return;
    };
    let to = Path::new(&to);
    std::fs::create_dir_all(to).unwrap();
    for (w, hgt, scale, name) in [(1400.0, 1000.0, 1.0, "big"), (1280.0, 720.0, 1.5, "small")] {
        let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
        d.session = true;
        let mut shell = Shell::new(vec![d]);
        shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
        shell.ui_scale = scale;
        let mut h = Harness::builder()
            .with_size(egui::vec2(w, hgt))
            .with_step_dt(0.05)
            .renderer(crisp_common::CpuRenderer::default())
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
        h.run_steps(3);
        settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
        h.state_mut().shell.home = true;
        h.run_steps(8);
        h.render()
            .unwrap()
            .save(to.join(format!("examples-{name}.png")))
            .unwrap();
    }
}

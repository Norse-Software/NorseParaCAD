#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Send to Slicer (the Print tab): slicers are found from desktop files by the types they open,
//! their `Exec` line is followed, the file is one argument of its own, what the AppImage put in
//! the environment is taken out, and the window writes the plate as 3MF and starts the chosen
//! program. Every program here is a fake shell script that writes down how it was started; no
//! real slicer is ever run.

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::slicers::{self, Choice, Slicer, SlicerEnv};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn temp(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-slicer-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn vars(list: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    list.iter().map(|(k, v)| (k.into(), v.into())).collect()
}

/// A program that writes its arguments and its environment into `log` (one argument a line).
fn fake(path: &Path, log: &Path) {
    let script = format!(
        "#!/bin/sh\n{{ for a in \"$@\"; do printf '%s\\n' \"$a\"; done; }} > '{log}.args'\n\
         env > '{log}.env'\nmv '{log}.args' '{log}'\n",
        log = log.display()
    );
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn lines_of(log: &Path) -> Vec<String> {
    let t = Instant::now();
    while !log.is_file() {
        assert!(t.elapsed() < Duration::from_secs(30), "{log:?} never came");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::read_to_string(log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn desktop(dir: &Path, file: &str, body: &str) {
    let apps = dir.join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(
        apps.join(file),
        format!("[Desktop Entry]\nType=Application\n{body}"),
    )
    .unwrap();
}

fn env_of(root: &Path, data: &[&Path]) -> SlicerEnv {
    SlicerEnv {
        data_dirs: data.iter().map(|d| d.to_path_buf()).collect(),
        config: root.join("config/slicer.json"),
        out_dir: root.join("out"),
        vars: vars(&[("PATH", "/usr/bin:/bin")]),
    }
}

#[test]
fn slicers_are_the_programs_that_say_they_open_stl_or_3mf() {
    let root = temp("find");
    let (user, system) = (root.join("user"), root.join("system"));
    desktop(
        &system,
        "org.example.Slice.desktop",
        "Name=Zeta Slice\nKeywords=slicer;\nExec=zs %F\nMimeType=model/3mf;\n",
    );
    desktop(
        &system,
        "viewer.desktop",
        "Name=Alpha View\nExec=view %f\nMimeType=model/stl;\n",
    );
    desktop(
        &system,
        "editor.desktop",
        "Name=Editor\nExec=edit %f\nMimeType=text/plain;\n",
    );
    desktop(
        &system,
        "gone.desktop",
        "Name=Gone\nExec=gone %f\nMimeType=model/stl;\n",
    );
    desktop(&user, "gone.desktop", "Name=Gone\nExec=gone\nHidden=true\n");
    desktop(
        &system,
        "handler.desktop",
        "Name=Handler\nExec=h %u\nNoDisplay=true\nMimeType=model/stl;\n",
    );
    desktop(
        &system,
        "missing.desktop",
        "Name=Missing\nExec=m %f\nTryExec=/nowhere/at/all\nMimeType=model/stl;\n",
    );
    desktop(
        &system,
        "no.norsesoftware.norseparacad.desktop",
        "Name=ParaCAD\nExec=norseparacad %F\nMimeType=model/stl;\n",
    );
    // the user's own entry stands for the system's of the same name
    desktop(
        &user,
        "org.example.Slice.desktop",
        "Name=Zeta Slice mine\nKeywords=slicer;\nExec=\"/opt/my slicer/zs\" --x %U\nMimeType=model/3mf;\n",
    );
    let found = slicers::find(&env_of(&root, &[&user, &system]));
    let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
    // the one made for printing first, then the others that open the files
    assert_eq!(names, ["Zeta Slice mine", "Alpha View"]);
    assert_eq!(found[0].exec, ["/opt/my slicer/zs", "--x", "%U"]);
    assert!(slicers::find(&env_of(&root, &[&root.join("empty")])).is_empty());

    let dirs = slicers::data_dirs(&vars(&[
        ("HOME", "/h"),
        ("XDG_DATA_DIRS", "/a:/b/exports/share"),
    ]));
    for d in [
        "/h/.local/share",
        "/h/.local/share/flatpak/exports/share",
        "/a",
        "/b/exports/share",
        "/var/lib/flatpak/exports/share",
    ] {
        assert!(dirs.contains(&PathBuf::from(d)), "{d} in {dirs:?}");
    }
}

#[test]
fn the_exec_line_is_followed_with_the_file_as_one_argument() {
    let s = |exec: &str| Slicer {
        id: "x.desktop".into(),
        name: "X".into(),
        exec: slicers::split_exec(exec),
        file: "/d/x.desktop".into(),
        for_printing: true,
    };
    let file = Path::new("/tmp/a b \"c\" 'd' $(e).3mf");
    let f = file.to_str().unwrap();
    let line = |exec: &str| -> Vec<String> {
        slicers::command_line(&s(exec), file)
            .into_iter()
            .map(|a| a.into_string().unwrap())
            .collect()
    };
    // a Flatpak export keeps its file forwarding marks around the file
    assert_eq!(
        line("/usr/bin/flatpak run --file-forwarding org.x @@u %U @@"),
        [
            "/usr/bin/flatpak",
            "run",
            "--file-forwarding",
            "org.x",
            "@@u",
            f,
            "@@"
        ]
    );
    assert_eq!(line("prog %f"), ["prog", f]);
    assert_eq!(line("prog --new"), ["prog", "--new", f]);
    assert_eq!(
        line("prog --open=%f %i %c 100%%"),
        ["prog", &format!("--open={f}"), "X", "100%"]
    );
    assert_eq!(
        slicers::split_exec(r#""/opt/a b/p" "q\"r" s"#),
        ["/opt/a b/p", "q\"r", "s"]
    );
}

#[test]
fn the_appimage_environment_is_taken_out_of_the_one_a_program_is_started_with() {
    let appdir = "/tmp/.mount_X";
    let cleaned = slicers::clean_env(&vars(&[
        ("APPDIR", appdir),
        ("APPIMAGE", "/h/N.AppImage"),
        ("ARGV0", "n"),
        ("OWD", "/h"),
        ("SF_SOFTWARE", "1"),
        ("VK_ICD_FILENAMES", "/x/lvp.json"),
        ("LD_LIBRARY_PATH", "/tmp/.mount_X/usr/lib:/opt/mine"),
        ("XDG_DATA_DIRS", "/tmp/.mount_X/usr/share"),
        ("PATH", "/usr/bin:/bin"),
        ("LANG", "C.UTF-8"),
    ]));
    assert_eq!(
        cleaned,
        vars(&[
            ("LD_LIBRARY_PATH", "/opt/mine"),
            ("PATH", "/usr/bin:/bin"),
            ("LANG", "C.UTF-8"),
        ])
    );
    // outside an AppImage the person's own variables stay
    let own = vars(&[("LD_LIBRARY_PATH", "/opt/mine"), ("VK_ICD_FILENAMES", "/v")]);
    assert_eq!(slicers::clean_env(&own), own);
}

#[test]
fn a_program_is_started_without_a_shell_with_the_path_as_one_argument() {
    let root = temp("start");
    let log = root.join("log");
    let program = root.join("my slicer");
    fake(&program, &log);
    let mut env = env_of(&root, &[]);
    env.vars = vars(&[
        ("PATH", "/usr/bin:/bin"),
        ("APPDIR", "/appdir"),
        ("APPIMAGE", "/x.AppImage"),
        ("LD_LIBRARY_PATH", "/appdir/usr/lib"),
    ]);
    let choice = Choice::Program(program.clone());
    // spaces, quotes, a dollar and a leading dash, given as a relative name
    let name = "-it's \"a\" $HOME part.3mf";
    let t = Instant::now();
    // (a script just written may still count as open for writing in a forked process)
    while let Err(e) = slicers::open(&env, &[], &choice, Path::new(name)) {
        assert!(t.elapsed() < Duration::from_secs(10), "{e}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let args = lines_of(&log);
    let expected = std::env::current_dir().unwrap();
    // the working folder of `open` is the file's own, so the name is made absolute first
    assert_eq!(args, [expected.join(name).to_str().unwrap()]);
    let seen = std::fs::read_to_string(root.join("log.env")).unwrap();
    for gone in ["APPDIR=", "APPIMAGE=", "LD_LIBRARY_PATH="] {
        assert!(!seen.lines().any(|l| l.starts_with(gone)), "{seen}");
    }

    assert!(slicers::can_run(&program));
    assert!(!slicers::can_run(&log), "a text file is no program");
    assert!(!slicers::can_run(Path::new("my slicer")), "not absolute");
    // the choice is remembered
    for c in [choice, Choice::Found("a.desktop".into())] {
        c.save(&env.config).unwrap();
        assert_eq!(Choice::load(&env.config), Some(c));
    }
}

/// A window with a box in a part, in the Print tab, looking for slicers in `env`.
fn window(env: SlicerEnv, project: &Path) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.to_path_buf()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    shell.slicer.env = Some(env);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let r = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    assert_eq!(r["ok"], Value::Bool(true), "{r}");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_by_label("Print").click();
    h.run_steps(5);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(5);
}

fn press(h: &mut Harness<'static, App>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(5);
}

#[test]
fn the_window_lists_the_slicers_writes_the_plate_and_starts_the_one_chosen() {
    let root = temp("window");
    let data = root.join("data");
    let (one, two) = (root.join("one"), root.join("two"));
    fake(&one, &root.join("one.log"));
    fake(&two, &root.join("two.log"));
    for (file, name, program) in [
        ("a.desktop", "Aa Slicer", &one),
        ("b.desktop", "Bb Slicer", &two),
    ] {
        desktop(
            &data,
            file,
            &format!(
                "Name={name}\nKeywords=slicer;\nExec={} --open %f\nMimeType=model/3mf;\n",
                program.display()
            ),
        );
    }
    let env = env_of(&root, &[&data]);
    let mut h = window(env.clone(), &root);
    press(&mut h, Role::Button, "Send to Slicer");
    assert!(h.state().shell.slicer.win.is_some(), "the window opened");
    press(&mut h, Role::RadioButton, "Bb Slicer");
    press(&mut h, Role::Button, "OK");
    settle(&mut h, "the file", |a| {
        a.shell.slicer.pending.is_none() && a.shell.status.starts_with("Sent to")
    });
    let file = env.out_dir.join("Part1.3mf");
    assert_eq!(
        lines_of(&root.join("two.log")),
        ["--open".to_owned(), file.display().to_string()]
    );
    assert_eq!(&std::fs::read(&file).unwrap()[..2], b"PK", "a 3MF package");
    assert!(!root.join("one.log").exists(), "only the chosen one starts");

    // the choice is remembered; another program is picked by typing its path
    press(&mut h, Role::Button, "Send to Slicer");
    let w = h.state().shell.slicer.win.as_ref().unwrap();
    assert_eq!(w.selected, Some(1));
    press(&mut h, Role::RadioButton, "Another program");
    h.get_by_role_and_label(Role::TextInput, "Program file")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Program file")
        .type_text("/nowhere/slicer");
    h.run_steps(3);
    press(&mut h, Role::Button, "OK");
    let w = h.state().shell.slicer.win.as_ref().expect("still open");
    assert!(
        w.error.as_deref().unwrap().contains("not a program"),
        "{:?}",
        w.error
    );
    std::fs::remove_file(root.join("one.log")).ok();
    h.state_mut().shell.slicer.win.as_mut().unwrap().path = one.display().to_string();
    h.run_steps(3);
    press(&mut h, Role::Button, "OK");
    assert_eq!(
        lines_of(&root.join("one.log")),
        [file.display().to_string()]
    );
    assert_eq!(
        Choice::load(&env.config),
        Some(Choice::Program(one.clone()))
    );

    // Cancel sends nothing
    press(&mut h, Role::Button, "Send to Slicer");
    press(&mut h, Role::Button, "Cancel");
    assert!(h.state().shell.slicer.win.is_none());
    assert!(h.state().shell.slicer.pending.is_none());
}

#[test]
fn with_no_slicer_installed_the_window_says_so_and_nothing_can_be_sent_blind() {
    let root = temp("none");
    let mut h = window(env_of(&root, &[&root.join("data")]), &root);
    press(&mut h, Role::Button, "Send to Slicer");
    assert!(h.query_by_label_contains("No slicer was found").is_some());
    press(&mut h, Role::Button, "OK");
    assert!(
        h.state().shell.slicer.win.is_some(),
        "OK is grey: nothing chosen"
    );
    assert!(h.state().shell.slicer.pending.is_none());
}

#[test]
fn with_several_plates_the_one_shown_is_sent() {
    let root = temp("plates");
    let program = root.join("slicer");
    fake(&program, &root.join("one.log"));
    let env = env_of(&root, &[&root.join("data")]);
    Choice::Program(program).save(&env.config).unwrap();
    let mut h = window(env.clone(), &root);
    let r =
        h.state()
            .shell
            .live
            .as_ref()
            .unwrap()
            .host
            .call_as("test", "print.plate_add", json!({}));
    assert_eq!(r["ok"], Value::Bool(true), "{r}");
    settle(&mut h, "the two plates", |a| {
        a.shell.print_plates().len() == 2
    });
    press(&mut h, Role::Button, "Send to Slicer");
    press(&mut h, Role::Button, "OK");
    settle(&mut h, "the file", |a| {
        a.shell.slicer.pending.is_none() && !a.shell.status.starts_with("Writing")
    });
    let file = env.out_dir.join("Part1-plate1.3mf");
    assert!(
        h.state().shell.status.starts_with("Sent to slicer"),
        "{}",
        h.state().shell.status
    );
    assert_eq!(
        lines_of(&root.join("one.log")),
        [file.display().to_string()]
    );
    assert!(file.is_file());
}

use std::path::PathBuf;

use eframe::egui;
use sf_gui::app::App;
use sf_gui::docs;
use sf_gui::driver::Driver;
use sf_gui::shell::Shell;

/// The source tree, for the `--examples` development switch: the folder in `NORSE_PARACAD_ROOT`, else
/// the nearest folder above the program that holds the example files, else (in a debug build only)
/// the folder this build was made in. A release build carries no build path, and the program works
/// from anywhere (an AppImage on another machine) without any of this: only `--examples` looks.
fn source_tree() -> Option<PathBuf> {
    let has_examples = |p: &std::path::Path| p.join("oracle/examples/excavator").is_dir();
    if let Some(dir) = sf_core::names::env_var_os("ROOT").map(PathBuf::from) {
        return has_examples(&dir).then_some(dir);
    }
    if let Some(found) = std::env::current_exe().ok().and_then(|exe| {
        exe.ancestors()
            .skip(1)
            .find(|a| has_examples(a))
            .map(PathBuf::from)
    }) {
        return Some(found);
    }
    #[cfg(debug_assertions)]
    let dev = Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    #[cfg(not(debug_assertions))]
    let dev: Option<PathBuf> = None;
    dev.filter(|d| has_examples(d))
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let flag = |n: &str| args.iter().any(|a| a == n);
    let value = |n: &str| {
        args.iter()
            .position(|a| a == n)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    // --version: the program, its version and its publisher, and leave
    if flag("--version") || flag("-V") {
        println!(
            "{} {} ({}, {})",
            sf_core::APP_NAME,
            sf_core::DISPLAY_VERSION,
            sf_core::names::BINARY,
            sf_core::PUBLISHER
        );
        return Ok(());
    }
    // --help: say how to start it, with no window and without touching any settings, and leave
    if flag("--help") || flag("-h") {
        println!(
            "{} {}\n\nusage: {} [FILE]\n       {} --version | --selftest | --help\n       {} update check|install ...\n\n\
             FILE            open this document on start\n\
             --version, -V   print the version and leave\n\
             --mcp-stdio     for an AI program: speak MCP on standard input and output with\n\
             \x20                the window that is open (the Agent settings show the text to paste)\n\
             --no-agent      do not open the way in for an AI program\n\
             --selftest      check that the program works on this computer, and leave\n\
             --help, -h      print this text and leave\n\
             update          check for a newer version, or install it (see 'update' below)\n\n{}",
            sf_core::APP_NAME,
            sf_core::DISPLAY_VERSION,
            sf_core::names::BINARY,
            sf_core::names::BINARY,
            sf_core::names::BINARY,
            sf_gui::updatecli::USAGE
        );
        return Ok(());
    }
    // update check|install: the commands update.check / update.install with no window, and
    // leave (the only way the program asks the network besides the button on Home and in About)
    if args.get(1).map(String::as_str) == Some("update") {
        let r = sf_gui::updatecli::run(args.get(2..).unwrap_or_default());
        print!("{}", r.out);
        eprint!("{}", r.err);
        std::process::exit(r.code);
    }
    // --mcp-stdio: the way an AI program (Claude, Antigravity, ...) reaches the window that is
    // already open: it starts this and speaks MCP on its standard input and output
    if flag("--mcp-stdio") {
        let dir = value("--run-dir").map_or_else(sf_mcp::local::default_dir, PathBuf::from);
        match sf_mcp::local::attach_blocking(&dir) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("{}: {e}", sf_core::names::BINARY);
                std::process::exit(1);
            }
        }
    }
    // a link made for an AI program follows this AppImage if it has a new name
    sf_gui::agentlink::refresh_if_present();
    // --selftest: look at itself with no window, say what was found, and leave
    if flag("--selftest") {
        let (text, ok) = sf_gui::selftest::report(&sf_gui::selftest::run());
        print!("{text}");
        std::process::exit(sf_gui::selftest::exit_code(ok));
    }
    // --examples: the old programs's two example documents and a tree of a thousand nodes, to look
    // at (nothing is made with them); --live: an empty part (--plate: with a plate in it, for the
    // probe scripts) and a way in for an agent over a socket;
    // otherwise: a session with an empty part, which the buttons work on
    let live = flag("--live");
    let plate = flag("--plate");
    let examples = flag("--examples");
    // the program opens on the Home tab with nothing open; a scripted run or the example set starts
    // in the view with an empty part, and a file named on the command line is opened
    let on_home =
        flag("--home") || !(examples || value("--scenario").is_some() || flag("--no-home"));
    let blank = on_home && !live;
    let file = sf_gui::home::file_argument(&args);
    let docs = if examples {
        let Some(root) = source_tree() else {
            eprintln!(
                "--examples needs the source tree (the old program's example files): set \
                 NORSE_PARACAD_ROOT to its folder"
            );
            std::process::exit(2);
        };
        docs::open_all(&root)
    } else {
        let title = if blank { "" } else { "Part1.sforge" };
        let mut d = docs::Doc::new(title, docs::Kind::Part, vec![], vec![]);
        d.session = true;
        vec![d]
    };
    let mut shell = Shell::new(docs);
    if !examples || live {
        let level = match value("--level").as_deref() {
            Some("never") => sf_mcp::gate::WriteLevel::Never,
            Some("destructive" | "ask-destructive") => sf_mcp::gate::WriteLevel::AskDestructive,
            _ => sf_mcp::gate::WriteLevel::AskAlways,
        };
        // the way in for an agent is open unless `--no-agent` says otherwise: the key and the socket
        // are the person's own (mode 0600) and every change still asks, as the agent panel says
        let socket = (live || flag("--agent") || !flag("--no-agent"))
            .then(|| value("--run-dir").map_or_else(sf_mcp::local::default_dir, PathBuf::from));
        // a folder the socket cannot be made in (a path too long for a socket, no right to make
        // it) is said in words with exit code 2, before anything starts; it used to panic
        if let Some(dir) = &socket
            && let Err(e) = sf_mcp::local::prepare_dir(dir)
        {
            eprintln!("error: the agent's folder (--run-dir, or SF_RUN_DIR) cannot be used: {e}");
            std::process::exit(2);
        }
        // the person's own session writes where they choose; only the check run (--live) is kept in a
        // folder of its own
        let project = live.then(|| {
            let p = std::env::temp_dir().join(format!("sf-gui-{}", std::process::id()));
            std::fs::create_dir_all(&p).expect("a project folder");
            p
        });
        shell.live = Some(if blank {
            sf_gui::live::Live::start_blank(project, socket, level)
        } else {
            sf_gui::live::Live::start(project, socket, level, plate)
        });
        if live {
            shell.docs = vec![{
                let mut d = docs::Doc::new(
                    if plate { "Plate.pdat" } else { "Part1.sforge" },
                    docs::Kind::Part,
                    vec![],
                    vec![],
                );
                d.session = true;
                d
            }];
        }
    }
    // what was set last time, unless asked to start fresh
    if !flag("--no-settings") {
        // the units new documents start with
        sf_gui::measureui::load_default_units();
        let path = value("--settings").map_or_else(sf_gui::settings::default_path, PathBuf::from);
        shell.apply_settings(&sf_gui::settings::Settings::load(&path));
        // where the file dialog stood last time, and its view
        shell.file_memory = sf_gui::filebrowser::Memory::load(
            &path.with_file_name(sf_gui::filebrowser::MEMORY_FILE),
        );
        if shell.last_folder.is_none() {
            shell.last_folder = shell.file_memory.folder.clone().filter(|f| f.is_dir());
        }
        // autosave's copies, and those of a run that stopped without cleaning up (the settings
        // folder; a run that starts fresh keeps none)
        let autosave = path.with_file_name(sf_gui::autosave::SETTINGS_FILE);
        // the log and the crash notes, in the settings folder: a crash of the last run is told
        let logs = path.with_file_name(sf_gui::diagnostics::LOG_FOLDER);
        sf_gui::diagnostics::start_log(&logs);
        sf_gui::diagnostics::log(&format!(
            "start: {} {}, {}",
            sf_core::APP_NAME,
            sf_core::DISPLAY_VERSION,
            sf_gui::diagnostics::system()
        ));
        shell.crash_note = sf_gui::diagnostics::take_crash_notes(&logs);
        sf_gui::diagnostics::install_panic_hook(logs);
        shell.settings_path = Some(path);
        if shell.live.is_some() {
            shell.autosave_start(sf_gui::recovery::root(), Some(&autosave));
        }
    }
    // nothing can connect without the agent socket: the panel starts closed (View > Agent panel
    // opens it)
    shell.close_agent_panel_without_socket();
    let mut app = App::new(shell);
    // the real program may start the browser and, after an update, the new AppImage
    app.shell.spawns_processes = true;
    // "--hook 8:approve" does something at a second, for the check scripts
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--hook"
            && let Some((t, what)) = it.next().and_then(|h| h.split_once(':'))
        {
            app.hooks.push(sf_gui::app::Hook {
                at: t.parse().unwrap_or(0.0),
                action: what.to_owned(),
                done: false,
            });
        }
    }
    app.bench = flag("--bench");
    app.print_layout = flag("--print-layout");
    app.spacemouse_on = !flag("--no-spacemouse") && !flag("--bench");
    app.exit_after = value("--exit-after").and_then(|s| s.parse().ok());
    if flag("--light") {
        app.shell.dark = false;
    }
    if let Some(z) = value("--ui-scale").and_then(|s| s.parse::<f32>().ok()) {
        app.shell.set_scale(z);
    }
    if let Some(t) = value("--tab").and_then(|s| s.parse::<usize>().ok()) {
        app.shell.ribbon_tab = t;
    }
    if flag("--basic") {
        app.shell.edition = sf_gui::ribbon::Edition::Basic;
    }
    if on_home {
        app.shell.home = true;
        // a file named on the command line is opened; Home gives way when it is there
        if let Some(f) = &file
            && app.shell.live.is_some()
        {
            app.shell.open_path(f);
        }
    }
    if let Some(scenario) = value("--scenario") {
        app.driver = Some(match scenario.as_str() {
            "demo" => Driver::demo(),
            "text" => Driver::text(),
            "drag" => Driver::drag_panel(),
            "hover" => Driver::hover_ribbon(),
            other => panic!("no scenario {other}"),
        });
    }
    if let Some(a) = value("--active").and_then(|s| s.parse::<usize>().ok()) {
        app.shell.active = a;
    }
    app.forget_changes();
    let size = value("--size")
        .and_then(|s| {
            s.split_once('x').map(|(w, h)| {
                (
                    w.parse::<f32>().unwrap_or(1280.0),
                    h.parse::<f32>().unwrap_or(800.0),
                )
            })
        })
        .unwrap_or((1280.0, 800.0));
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([size.0, size.1])
            .with_title(sf_core::APP_NAME)
            .with_app_id(sf_core::names::APP_ID),
        ..Default::default()
    };
    if let Ok(icon) = eframe::icon_data::from_png_bytes(sf_gui::ICON_PNG) {
        options.viewport = options.viewport.with_icon(icon);
    }
    if flag("--no-vsync") {
        options.wgpu_options.surface.present_mode = eframe::wgpu::PresentMode::AutoNoVsync;
    }
    if flag("--force-software") && std::env::var_os("SF_SOFTWARE").is_none() {
        relaunch_in_software("asked for with --force-software");
    }
    let gpu_watch = app.shell.gpu_watch.clone();
    let run = eframe::run_native(
        sf_core::APP_NAME,
        options,
        Box::new(|cc| {
            sf_gui::fonts::install(&cc.egui_ctx);
            // a full graphics memory is told, not a panic
            if let Some(r) = &cc.wgpu_render_state {
                sf_gui::gpumem::install(&r.device, &gpu_watch);
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(eframe::Error::Wgpu(e)) = &run {
        // no Vulkan driver that works: the software one that travels with the program (an AppImage
        // built on the development machine) or sits in the system is tried once
        if std::env::var_os("SF_SOFTWARE").is_none() && lavapipe_icd().is_some() {
            relaunch_in_software(&format!("no usable GPU driver ({e})"));
        }
        sf_gui::novulkan::show(Some(&e.to_string()));
        std::process::exit(2);
    }
    run
}

/// Where the lavapipe software driver's description is: with the program if it travels in an
/// AppImage, else where the system keeps it.
fn lavapipe_icd() -> Option<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("SF_LAVAPIPE_ICD") {
        candidates.push(std::path::PathBuf::from(p));
    }
    if let Some(dir) = std::env::var_os("APPDIR") {
        candidates.push(std::path::Path::new(&dir).join("usr/share/vulkan/icd.d/lvp_icd.json"));
    }
    candidates.push("/usr/share/vulkan/icd.d/lvp_icd.x86_64.json".into());
    candidates.push("/usr/share/vulkan/icd.d/lvp_icd.json".into());
    candidates.into_iter().find(|p| p.exists())
}

/// Start this program again with only the software Vulkan driver visible, and finish with its
/// answer. Does not return.
fn relaunch_in_software(why: &str) -> ! {
    println!(
        "{}",
        serde_json::json!({"event": "software_fallback", "why": why})
    );
    let Some(icd) = lavapipe_icd() else {
        sf_gui::novulkan::show(None);
        std::process::exit(2);
    };
    let me = std::env::current_exe().expect("own path");
    let status = std::process::Command::new(me)
        .args(std::env::args().skip(1))
        .env("VK_ICD_FILENAMES", &icd)
        .env("SF_SOFTWARE", "1")
        .status();
    std::process::exit(status.ok().and_then(|s| s.code()).unwrap_or(2));
}

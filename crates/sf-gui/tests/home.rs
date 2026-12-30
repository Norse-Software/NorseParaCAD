#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The start screen (Home): the panel on the left with the program, its version, the project and
//! four buttons; the four tiles that start a document; the list of recent files, kept in the
//! settings; the hint in the status line; and that it all fits at 100 % and 200 %. Clicks are
//! pointer events at the place the control is drawn.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-home-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const TILE_PART: &str = "Part: A single solid body (.sforge)";
const TILE_ASSEMBLY: &str = "Assembly: Parts placed together (.sforge)";
const TILE_CAM: &str = "CAM Sheet: Flat parts nested to cut (.sforge)";
const TILE_DRAWING: &str = "Drawing: Sheets of views (.sforge)";
const TILES: [&str; 4] = [TILE_PART, TILE_ASSEMBLY, TILE_CAM, TILE_DRAWING];
const BUTTONS: [&str; 4] = ["Open...", "New Part", "New Assembly", "New CAM Sheet"];
const HINT: &str = "Start a new part, or open one you saved earlier.";
const EMPTY: &str = "Nothing opened yet. Start a new part, or open an existing one.";

/// The window as the program starts: a session with an empty part, and the start screen in front.
fn window_sized(project: Option<PathBuf>, size: egui::Vec2, scale: f32) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(project, None, WriteLevel::AskAlways, false));
    shell.ui_scale = scale;
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state_mut().shell.home = true;
    h.run_steps(4);
    h
}

fn window() -> Harness<'static, App> {
    window_sized(None, egui::vec2(1400.0, 900.0), 1.0)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

/// A click of the mouse where the control is drawn.
fn click_on(h: &mut Harness<'static, App>, label: &str) {
    let at = h.get_by_role_and_label(Role::Button, label).rect().center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

/// The Home tab of the strip under the screen (the title over the ribbon says Home too).
fn home_tab(h: &Harness<'static, App>) -> egui::Rect {
    h.get_all_by_label("Home")
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap()
}

fn open_ids(a: &App) -> Vec<String> {
    a.shell.docs.iter().filter_map(|d| d.id.clone()).collect()
}

fn rect(h: &Harness<'static, App>, label: &str) -> egui::Rect {
    h.get_by_role_and_label(Role::Button, label).rect()
}

#[test]
fn the_start_screen_has_its_panel_buttons_tiles_and_headings() {
    let mut h = window();
    h.get_by_label("Norse ParaCAD");
    // the version the workspace gives the program, with the release label
    let manifest = include_str!("../../../Cargo.toml");
    let version = manifest
        .lines()
        .skip_while(|l| l.trim() != "[workspace.package]")
        .find_map(|l| l.strip_prefix("version = "))
        .unwrap()
        .trim_matches('"');
    h.get_by_label(&format!("Version {version} alpha"));
    h.get_by_label("Project");
    h.get_by_role_and_label(Role::Button, "Project Default");
    for b in BUTTONS {
        let n = h.get_by_role_and_label(Role::Button, b);
        assert!(!n.accesskit_node().is_disabled(), "{b}");
    }
    for t in TILES {
        h.get_by_role_and_label(Role::Button, t);
    }
    h.get_by_role_and_label(Role::Label, "New");
    h.get_by_role_and_label(Role::Label, "Recent");
    h.get_by_label(EMPTY);
    h.get_by_label("Parts, assemblies, CAM sheets and drawings are all .sforge files.");
    // the tab at the bottom, and the line under it
    let tab = home_tab(&h);
    assert!(tab.top() > rect(&h, TILE_PART).bottom());
    assert_eq!(h.state().shell.status, HINT);
    // the four left buttons are equally wide and stacked in this order
    let r: Vec<egui::Rect> = BUTTONS.iter().map(|b| rect(&h, b)).collect();
    for w in r.windows(2) {
        assert!((w[0].width() - w[1].width()).abs() < 0.5);
        assert!(w[1].top() >= w[0].bottom() - 0.5, "{w:?}");
    }
    // the panel is narrow: the buttons end left of the tiles
    assert!(r[0].right() < rect(&h, TILE_PART).left());
    assert!(r[0].width() < 200.0 && r[0].width() > 100.0, "{:?}", r[0]);
    // the status line goes back to the hint each time the screen comes up
    h.state_mut().shell.home = false;
    h.run_steps(2);
    h.state_mut().shell.status = "Something else".into();
    h.state_mut().shell.home = true;
    h.run_steps(2);
    assert_eq!(h.state().shell.status, HINT);
    // and a message given while it is up stays
    h.state_mut().shell.status = "Open: no such file".into();
    h.run_steps(2);
    assert_eq!(h.state().shell.status, "Open: no such file");
}

#[test]
fn the_project_is_the_folder_of_the_session() {
    let dir = scratch("proj").join("Gearbox");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = window_sized(Some(dir.clone()), egui::vec2(1400.0, 900.0), 1.0);
    h.get_by_role_and_label(Role::Button, "Project Gearbox");
    // a click shows the files of that folder
    click_on(&mut h, "Project Gearbox");
    let p = h.state().shell.picking.as_ref().expect("the file dialog");
    assert_eq!(p.purpose, Purpose::Open);
    assert_eq!(h.state().shell.last_folder.as_deref(), Some(dir.as_path()));
}

#[test]
fn on_the_start_screen_the_ribbon_shows_only_what_works_and_says_where_the_rest_is() {
    let mut h = window();
    // the 3D Model tab: no greyed buttons (run 4: a whole tab of them looked broken), one line
    // that says where its tools are
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::Button, "Extrude").is_none());
    h.get_by_label(&sf_gui::home::ribbon_note("3D Model", false));
    assert!(!ribbon_more_buttons(&h));
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(3);
    for b in ["New", "Open"] {
        // the quick bar has them too: the ribbon's as well as the bar's can be used
        let all: Vec<bool> = h
            .get_all_by_role_and_label(Role::Button, b)
            .map(|n| n.accesskit_node().is_disabled())
            .collect();
        assert_eq!(all, [false, false], "{b}");
    }
    // the Document group stays (New and Open are in it), its other buttons greyed; the Exchange
    // group needs a document and is left out, with the line in its place
    for b in ["Save As", "Save a Copy"] {
        let n = h.get_by_role_and_label(Role::Button, b);
        assert!(n.accesskit_node().is_disabled(), "{b}");
    }
    for b in ["Export STEP", "Import"] {
        assert!(h.query_by_role_and_label(Role::Button, b).is_none(), "{b}");
    }
    h.get_by_label(&sf_gui::home::ribbon_note("File", true));
    // a document in front: they come back
    h.state_mut().shell.home = false;
    h.run_steps(3);
    for b in ["Save As", "Export STEP"] {
        let n = h.get_by_role_and_label(Role::Button, b);
        assert!(!n.accesskit_node().is_disabled(), "{b}");
    }
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    let ex = h.get_by_role_and_label(Role::Button, "Extrude");
    assert!(!ex.accesskit_node().is_disabled());
    assert!(
        h.query_by_label_contains("work in a document: start one")
            .is_none()
    );
}

/// Whether the ribbon has its "More buttons" menu button now.
fn ribbon_more_buttons(h: &Harness<'static, App>) -> bool {
    h.query_by_label("More buttons").is_some()
}

#[test]
fn each_tile_makes_its_kind_of_document_and_leaves_the_start_screen() {
    let mut h = window();
    for (tile, kind, title) in [
        (TILE_PART, DocKind::Part, "Part2"),
        (TILE_ASSEMBLY, DocKind::Assembly, "Assembly1"),
        (TILE_CAM, DocKind::Cam, "Cutting1"),
        (TILE_DRAWING, DocKind::Drawing, "Drawing1"),
    ] {
        h.state_mut().shell.home = true;
        h.run_steps(3);
        let before = open_ids(h.state()).len();
        click_on(&mut h, tile);
        settle(&mut h, title, |a| open_ids(a).len() == before + 1);
        h.run_steps(3);
        let s = &h.state().shell;
        assert!(!s.home, "{tile}: the new document is shown");
        assert_eq!(s.docs[s.active].session_kind, Some(kind), "{tile}");
        assert_eq!(s.docs[s.active].title, title, "{tile}");
        assert!(h.query_by_label(EMPTY).is_none(), "{tile}: home is gone");
    }
}

#[test]
fn the_buttons_on_the_left_make_documents_and_open_asks_for_a_file() {
    let mut h = window();
    for (button, kind) in [
        ("New Part", DocKind::Part),
        ("New Assembly", DocKind::Assembly),
        ("New CAM Sheet", DocKind::Cam),
    ] {
        h.state_mut().shell.home = true;
        h.run_steps(3);
        let before = open_ids(h.state()).len();
        click_on(&mut h, button);
        settle(&mut h, button, |a| open_ids(a).len() == before + 1);
        h.run_steps(3);
        let s = &h.state().shell;
        assert!(!s.home, "{button}");
        assert_eq!(s.docs[s.active].session_kind, Some(kind), "{button}");
    }
    h.state_mut().shell.home = true;
    h.run_steps(3);
    assert!(h.state().shell.picking.is_none());
    click_on(&mut h, "Open...");
    let p = h.state().shell.picking.as_ref().expect("the file dialog");
    assert_eq!(p.purpose, Purpose::Open);
    assert_eq!(open_ids(h.state()).len(), 4, "nothing new was made");
}

/// Save the active part to a file the way the Save As dialog does.
fn save_as(h: &mut Harness<'static, App>, file: &std::path::Path) {
    h.state_mut().shell.home = false;
    h.run_steps(2);
    h.state_mut().shell.run_command("Box");
    let a = h.state().shell.active;
    settle(h, "the box", |s| s.shell.docs[a].modified);
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.to_path_buf());
    let want = file.display().to_string();
    settle(h, "the save", |s| {
        s.shell.docs[a].path.as_deref() == Some(want.as_str())
    });
    h.run_steps(2);
}

#[test]
fn a_saved_part_is_listed_with_its_folder_and_a_click_opens_it_again() {
    let dir = scratch("recent");
    let file = dir.join("bracket.sforge");
    let mut h = window();
    save_as(&mut h, &file);
    assert!(file.is_file());
    h.state_mut().shell.home = true;
    h.run_steps(3);
    assert!(
        h.query_by_label(EMPTY).is_none(),
        "the list is not empty now"
    );
    let row = rect(&h, "Open bracket.sforge");
    // the row is under the heading and the tiles
    assert!(
        row.top()
            > h.get_by_role_and_label(Role::Label, "Recent")
                .rect()
                .bottom()
    );
    assert!(row.top() > rect(&h, TILE_PART).bottom());
    // (a file that is open is shown, not opened a second time: close it, then open it again)
    h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "document.close",
        serde_json::json!({"discard": true}),
    );
    settle(&mut h, "it is closed", |a| open_ids(a).is_empty());
    h.state_mut().shell.home = true;
    h.run_steps(3);
    let before = open_ids(h.state()).len();
    click_on(&mut h, "Open bracket.sforge");
    settle(&mut h, "the file", |a| open_ids(a).len() == before + 1);
    h.run_steps(3);
    let s = &h.state().shell;
    assert!(!s.home);
    assert_eq!(s.docs[s.active].title, "bracket.sforge");
    assert_eq!(
        s.docs[s.active].path.as_deref(),
        Some(file.display().to_string().as_str())
    );
    assert_eq!(s.recent, [file.display().to_string()], "kept once");
}

#[test]
fn a_file_that_is_gone_is_not_listed() {
    let dir = scratch("gone");
    let here = dir.join("here.sforge");
    std::fs::write(&here, "x").unwrap();
    let mut h = window();
    h.state_mut().shell.recent = vec![
        dir.join("gone.sforge").display().to_string(),
        here.display().to_string(),
    ];
    h.run_steps(3);
    assert!(h.query_by_label("Open gone.sforge").is_none());
    h.get_by_role_and_label(Role::Button, "Open here.sforge");
    // and when the last one goes, the list says there is nothing
    std::fs::remove_file(&here).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Open here.sforge").is_none());
    h.get_by_label(EMPTY);
}

#[test]
fn eleven_files_keep_the_last_ten_and_a_file_used_again_goes_to_the_top() {
    let dir = scratch("eleven");
    let files: Vec<String> = (0..11)
        .map(|i| {
            let f = dir.join(format!("f{i:02}.sforge"));
            std::fs::write(&f, "x").unwrap();
            f.display().to_string()
        })
        .collect();
    let mut h = window();
    for f in &files {
        h.state_mut().shell.remember_file(f);
    }
    h.run_steps(3);
    let want: Vec<String> = files.iter().rev().take(10).cloned().collect();
    assert_eq!(h.state().shell.recent, want);
    assert!(
        h.query_by_label("Open f00.sforge").is_none(),
        "the oldest is gone"
    );
    // shown newest first, top to bottom
    let tops: Vec<f32> = (1..11)
        .rev()
        .map(|i| rect(&h, &format!("Open f{i:02}.sforge")).top())
        .collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "{tops:?}");
    // f03 again: at the top, and once
    h.state_mut().shell.remember_file(&files[3]);
    h.run_steps(3);
    let r = &h.state().shell.recent;
    assert_eq!(r[0], files[3]);
    assert_eq!(r.len(), 10);
    assert_eq!(r.iter().filter(|p| **p == files[3]).count(), 1);
    assert_eq!(r[1], files[10]);
    assert!(rect(&h, "Open f03.sforge").top() < rect(&h, "Open f10.sforge").top());
}

#[test]
fn the_recent_files_are_kept_in_the_settings_file() {
    let dir = scratch("settings");
    let path = dir.join("gui.json");
    let list: Vec<String> = (0..12).map(|i| format!("/work/p{i}.sforge")).collect();
    let s = Settings {
        recent: list[..3].to_vec(),
        ..Settings::default()
    };
    assert!(s.save(&path));
    let back = Settings::load(&path);
    assert_eq!(back.recent, list[..3]);
    assert_eq!(back, s);
    // more than ten in the file: the first ten
    std::fs::write(&path, serde_json::json!({ "recent": list }).to_string()).unwrap();
    assert_eq!(Settings::load(&path).recent, list[..10]);
    // and the window takes them, and gives them back
    let mut shell = Shell::new(vec![Doc::new("a", Kind::Part, vec![], vec![])]);
    shell.apply_settings(&back);
    assert_eq!(shell.recent, list[..3]);
    shell.remember_file("/work/new.sforge");
    assert_eq!(shell.settings().recent[0], "/work/new.sforge");
    assert_eq!(shell.settings().recent.len(), 4);
}

/// Every control of the screen is inside the window, none lies over another, and the tiles are
/// one row of equal ones.
fn fits(h: &Harness<'static, App>, extra: &[&str]) {
    let screen = h.ctx.content_rect();
    let mut labels: Vec<String> = BUTTONS
        .iter()
        .chain(TILES.iter())
        .map(|s| (*s).to_owned())
        .collect();
    labels.push("Project Default".into());
    labels.extend(extra.iter().map(|s| (*s).to_owned()));
    let rects: Vec<(String, egui::Rect)> = labels.iter().map(|l| (l.clone(), rect(h, l))).collect();
    for (l, r) in &rects {
        assert!(screen.contains_rect(*r), "{l} is outside {screen:?}: {r:?}");
    }
    for (i, (a, ra)) in rects.iter().enumerate() {
        for (b, rb) in &rects[i + 1..] {
            assert!(
                !ra.shrink(0.5).intersects(rb.shrink(0.5)),
                "{a} {ra:?} lies over {b} {rb:?}"
            );
        }
    }
    // above the document tabs and the status line
    let tab = home_tab(h);
    for (l, r) in &rects {
        assert!(
            r.bottom() <= tab.top() + 0.5,
            "{l} {r:?} reaches the tab {tab:?}"
        );
    }
    let t: Vec<egui::Rect> = TILES.iter().map(|l| rect(h, l)).collect();
    for w in t.windows(2) {
        assert!((w[0].width() - w[1].width()).abs() < 0.5, "{w:?}");
        assert!((w[0].top() - w[1].top()).abs() < 0.5, "{w:?}");
        assert!(w[1].left() > w[0].right(), "{w:?}");
    }
    // the headings are where they belong: New over the tiles, Recent under them
    assert!(h.get_by_role_and_label(Role::Label, "New").rect().bottom() <= t[0].top());
    assert!(h.get_by_role_and_label(Role::Label, "Recent").rect().top() >= t[0].bottom());
}

#[test]
fn everything_fits_at_100_and_at_200_percent() {
    let dir = scratch("fit");
    let files: Vec<String> = (0..2)
        .map(|i| {
            let f = dir.join(format!("plate{i}.sforge"));
            std::fs::write(&f, "x").unwrap();
            f.display().to_string()
        })
        .collect();
    for (size, scale) in [
        (egui::vec2(1400.0, 900.0), 1.0),
        (egui::vec2(1920.0, 1080.0), 2.0),
    ] {
        let mut h = window_sized(None, size, scale);
        let ppp = h.ctx.pixels_per_point();
        assert!((ppp - scale).abs() < 1e-3, "{ppp}");
        fits(&h, &[]);
        for f in &files {
            h.state_mut().shell.remember_file(f);
        }
        h.run_steps(3);
        fits(&h, &["Open plate0.sforge", "Open plate1.sforge"]);
        // at twice the size the tiles are twice as many pixels: the layout is in points
        let w = rect(&h, TILE_PART).width();
        assert!(w > 90.0, "{scale}: {w}");
    }
}

// ------------------------------------------------------------------ a picture of the screen

/// When `SF_HOME_PNG` names a file, the screen is drawn on the processor into it (to compare with
/// the target picture by eye). Nothing is written otherwise.
#[test]
fn a_picture_of_the_start_screen_when_asked_for() {
    let Some(out) = std::env::var_os("SF_HOME_PNG") else {
        return;
    };
    // the interface size, as SF_HOME_SCALE (1 to 2) says
    let scale = std::env::var("SF_HOME_SCALE")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(1.0);
    let mut h = window_sized(None, egui::vec2(2000.0, 1018.0), scale);
    h.state_mut().shell.status = String::new();
    h.state_mut().shell.home = false;
    h.run_steps(2);
    h.state_mut().shell.home = true;
    h.run_steps(4);
    let png = picture::draw(&h);
    std::fs::write(out, png).unwrap();
}

mod picture {
    //! A small software painter for egui's triangles: enough for a picture of a screen.
    use super::*;

    struct Tex {
        w: usize,
        h: usize,
        /// premultiplied
        px: Vec<[f32; 4]>,
    }

    fn texture(ctx: &egui::Context, id: egui::TextureId) -> Option<Tex> {
        if id == egui::TextureId::default() {
            let img = ctx.fonts(|f| f.image());
            return Some(from_color(&img));
        }
        let name = ctx.tex_manager().read().meta(id)?.name.clone();
        if name == "home-logo" {
            let icon = eframe::icon_data::from_png_bytes(sf_gui::ICON_PNG).ok()?;
            let img = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            return Some(from_color(&img));
        }
        let rest = name.strip_prefix("icon-")?;
        let (n, px) = rest.rsplit_once('-')?;
        let px: u32 = px.parse().ok()?;
        let icon = sf_icons::set()
            .get(n)
            .or_else(|| sf_icons::set().get("box"))?;
        let rgba = sf_icons::render(icon, px, &sf_icons::Palette::dark());
        let img = egui::ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &rgba);
        Some(from_color(&img))
    }

    fn from_color(img: &egui::ColorImage) -> Tex {
        Tex {
            w: img.size[0],
            h: img.size[1],
            px: img
                .pixels
                .iter()
                .map(|c| {
                    [
                        f32::from(c.r()) / 255.0,
                        f32::from(c.g()) / 255.0,
                        f32::from(c.b()) / 255.0,
                        f32::from(c.a()) / 255.0,
                    ]
                })
                .collect(),
        }
    }

    pub fn draw(h: &Harness<'static, App>) -> Vec<u8> {
        let ctx = &h.ctx;
        let ppp = ctx.pixels_per_point();
        let screen = ctx.content_rect();
        let (w, hh) = (
            (screen.width() * ppp) as usize,
            (screen.height() * ppp) as usize,
        );
        let mut buf = vec![[0.0f32, 0.0, 0.0, 1.0]; w * hh];
        let out = h.output().clone();
        let prims = ctx.tessellate(out.shapes, ppp);
        let mut cache: std::collections::HashMap<egui::TextureId, Option<Tex>> =
            std::collections::HashMap::new();
        for p in prims {
            let egui::epaint::Primitive::Mesh(mesh) = p.primitive else {
                continue;
            };
            let tex = cache
                .entry(mesh.texture_id)
                .or_insert_with(|| texture(ctx, mesh.texture_id));
            let clip = p.clip_rect;
            let (cx0, cy0) = ((clip.min.x * ppp).max(0.0), (clip.min.y * ppp).max(0.0));
            let (cx1, cy1) = (
                (clip.max.x * ppp).min(w as f32),
                (clip.max.y * ppp).min(hh as f32),
            );
            for t in mesh.indices.chunks(3) {
                let v = [
                    &mesh.vertices[t[0] as usize],
                    &mesh.vertices[t[1] as usize],
                    &mesh.vertices[t[2] as usize],
                ];
                let p: Vec<(f32, f32)> = v.iter().map(|v| (v.pos.x * ppp, v.pos.y * ppp)).collect();
                let area =
                    (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
                if area.abs() < 1e-6 {
                    continue;
                }
                let x0 = p
                    .iter()
                    .map(|q| q.0)
                    .fold(f32::MAX, f32::min)
                    .max(cx0)
                    .floor() as i64;
                let x1 = p
                    .iter()
                    .map(|q| q.0)
                    .fold(f32::MIN, f32::max)
                    .min(cx1)
                    .ceil() as i64;
                let y0 = p
                    .iter()
                    .map(|q| q.1)
                    .fold(f32::MAX, f32::min)
                    .max(cy0)
                    .floor() as i64;
                let y1 = p
                    .iter()
                    .map(|q| q.1)
                    .fold(f32::MIN, f32::max)
                    .min(cy1)
                    .ceil() as i64;
                for y in y0.max(0)..y1.min(hh as i64) {
                    for x in x0.max(0)..x1.min(w as i64) {
                        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                        if fx < cx0 || fx >= cx1 || fy < cy0 || fy >= cy1 {
                            continue;
                        }
                        let e = |a: (f32, f32), b: (f32, f32)| {
                            ((b.0 - a.0) * (fy - a.1) - (b.1 - a.1) * (fx - a.0)) / area
                        };
                        let l0 = e(p[1], p[2]);
                        let l1 = e(p[2], p[0]);
                        let l2 = e(p[0], p[1]);
                        if l0 < -1e-4 || l1 < -1e-4 || l2 < -1e-4 {
                            continue;
                        }
                        let mut c = [0.0f32; 4];
                        for (k, ck) in c.iter_mut().enumerate() {
                            let ch =
                                |v: &egui::epaint::Vertex| f32::from(v.color.to_array()[k]) / 255.0;
                            *ck = l0 * ch(v[0]) + l1 * ch(v[1]) + l2 * ch(v[2]);
                        }
                        if let Some(t) = tex {
                            let u = l0 * v[0].uv.x + l1 * v[1].uv.x + l2 * v[2].uv.x;
                            let vv = l0 * v[0].uv.y + l1 * v[1].uv.y + l2 * v[2].uv.y;
                            let tx = ((u * t.w as f32) as usize).min(t.w - 1);
                            let ty = ((vv * t.h as f32) as usize).min(t.h - 1);
                            let s = t.px[ty * t.w + tx];
                            for k in 0..4 {
                                c[k] *= s[k];
                            }
                        }
                        let d = &mut buf[y as usize * w + x as usize];
                        for k in 0..3 {
                            d[k] = c[k] + d[k] * (1.0 - c[3]);
                        }
                    }
                }
            }
        }
        let rgb: Vec<u8> = buf
            .iter()
            .flat_map(|c| [0, 1, 2].map(|k| (c[k].clamp(0.0, 1.0) * 255.0).round() as u8))
            .collect();
        sf_render::encode_png(&sf_render::Image {
            width: w as u32,
            height: hh as u32,
            rgb,
        })
        .unwrap()
    }
}

/// The window as `main` makes it when the program is started the usual way: nothing is open, no
/// part is made, and the start screen is up before the first frame. `file` is what the command line
/// names. `saved` is what the settings file said.
fn started_like_main(file: Option<&str>, saved: Option<&Settings>) -> Harness<'static, App> {
    let d = Doc::new("", Kind::Part, vec![], vec![]);
    let mut d = d;
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start_blank(None, None, WriteLevel::AskAlways));
    if let Some(s) = saved {
        shell.apply_settings(s);
    }
    let mut app = App::new(shell);
    app.shell.home = true;
    if let Some(f) = file {
        app.shell.open_path(f);
    }
    Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), app)
}

#[test]
fn the_program_opens_on_home_and_makes_a_part_only_when_asked() {
    // what the settings remember (a recent file, a closed agent panel) does not change that
    let dir = scratch("first-frame");
    let saved = Settings {
        recent: vec![dir.join("old.sforge").display().to_string()],
        agent_panel: false,
        ..Settings::default()
    };
    let mut h = started_like_main(None, Some(&saved));
    h.step();
    // the very first frame is the start screen
    assert!(h.state().shell.home);
    h.get_by_role_and_label(Role::Button, TILE_PART);
    h.get_by_label("Recent");
    assert_eq!(h.state().shell.status, HINT);
    // give the session time: it makes nothing and Home stays in front
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    assert!(h.state().shell.home, "Home stays in front");
    assert!(open_ids(h.state()).is_empty(), "no part has been made");
    let live = h.state().shell.live.as_ref().unwrap();
    assert!(
        live.host
            .call_as("gui", "document.list", serde_json::json!({}))["ok"]
            == true
    );
    assert!(
        h.query_by_label_contains("Part1").is_none(),
        "no tab for an empty part"
    );
    // New part: the part appears and Home gives way
    click_on(&mut h, "New Part");
    settle(&mut h, "the new part", |a| open_ids(a).len() == 1);
    h.run_steps(3);
    let s = &h.state().shell;
    assert!(!s.home);
    assert_eq!(s.docs[s.active].session_kind, Some(DocKind::Part));
}

#[test]
fn open_from_home_makes_the_file_the_only_document() {
    let dir = scratch("open-from-home");
    let file = dir.join("bracket.sforge");
    let mut w = window();
    save_as(&mut w, &file);
    drop(w);
    let mut h = started_like_main(None, None);
    h.step();
    assert!(h.state().shell.home && open_ids(h.state()).is_empty());
    h.state_mut().shell.file_picked(Purpose::Open, file.clone());
    settle(&mut h, "the file", |a| open_ids(a).len() == 1);
    h.run_steps(3);
    let s = &h.state().shell;
    assert!(!s.home);
    assert_eq!(s.docs[s.active].title, "bracket.sforge");
}

#[test]
fn a_file_named_on_the_command_line_is_opened_instead_of_home() {
    let a = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<String>>();
    assert_eq!(sf_gui::home::file_argument(&a(&["norseparacad"])), None);
    assert_eq!(
        sf_gui::home::file_argument(&a(&["norseparacad", "--no-settings", "--size", "800x600"])),
        None,
        "the value of a flag is no file"
    );
    assert_eq!(
        sf_gui::home::file_argument(&a(&["norseparacad", "--settings", "s.json", "/w/a.sforge"])),
        Some("/w/a.sforge".into())
    );
    let dir = scratch("cli");
    let file = dir.join("plate.sforge");
    let mut w = window();
    save_as(&mut w, &file);
    drop(w);
    let arg = file.display().to_string();
    let mut h = started_like_main(
        sf_gui::home::file_argument(&a(&["norseparacad", &arg])).as_deref(),
        None,
    );
    settle(&mut h, "the file", |a| open_ids(a).len() == 1);
    h.run_steps(3);
    let s = &h.state().shell;
    assert!(!s.home, "the file is in front, not Home");
    assert_eq!(s.docs[s.active].title, "plate.sforge");
}

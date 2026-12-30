#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The parts catalogue window drawn on the processor (`crisp_common::CpuRenderer`) in every look
//! (Frost, Navy and Rose, light and dark), with a bolt, a nut, a washer, a gear and a spring
//! chosen and with a search that finds nothing. The picture beside the form (the schematic of the
//! chosen part, `catalogueui::preview`) is checked to be there and drawn, inside the window and
//! clear of the form; and every look draws it in ink that stands out from the ground it is on.
//! With `NPC_SHOTS=<folder>` the pictures of the window are saved there to be looked at.
mod crisp_common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crisp_common::CpuRenderer;
use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::Look;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn window(look: Look, dark: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-catlook-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.look = look;
    shell.dark = dark;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 860.0))
        .with_step_dt(0.05)
        .renderer(CpuRenderer::default())
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state_mut().shell.catalogue_open();
    h.run_steps(3);
    listed(&mut h);
    h
}

fn listed(h: &mut Harness<'static, App>) {
    settle(h, "the list", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
    });
    h.run_steps(3);
}

/// Choose a kind (as a click on its row does) and wait for its numbers.
fn choose(h: &mut Harness<'static, App>, id: &str) {
    h.state_mut().shell.catalogue.as_mut().unwrap().expanded = Some(id.to_owned());
    h.run_steps(3);
    settle(h, "the read-out", |a| {
        let c = a.shell.catalogue.as_ref().unwrap();
        c.dims_asking.is_none() && c.shapes.keys().any(|k| k.split('|').next() == Some(id))
    });
    h.run_steps(4);
}

fn win_rect(h: &Harness<'static, App>) -> egui::Rect {
    h.ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
        .expect("the catalogue")
}

/// The picture of the catalogue window, cut out of the whole screen.
fn picture(h: &mut Harness<'static, App>) -> image::RgbaImage {
    let img = h.render().unwrap();
    let ppp = h.ctx.pixels_per_point();
    let r = win_rect(h);
    let (x, y) = ((r.min.x * ppp) as u32, (r.min.y * ppp) as u32);
    let w = ((r.width() * ppp) as u32).min(img.width() - x);
    let hh = ((r.height() * ppp) as u32).min(img.height() - y);
    image::imageops::crop_imm(&img, x, y, w, hh).to_image()
}

fn save(img: &image::RgbaImage, name: &str) {
    if let Ok(dir) = std::env::var("NPC_SHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        img.save(dir.join(format!("{name}.png"))).unwrap();
    }
}

fn look_name(look: Look, dark: bool) -> String {
    format!(
        "{}-{}",
        // the look's own word: a test of `look == Navy` would have written every new look's
        // pictures as "frost" over Frost's
        look.key(),
        if dark { "dark" } else { "light" }
    )
}

/// The kinds walked: one of every family the picture draws.
const KINDS: [&str; 22] = [
    "iso4017",
    "iso4032",
    "iso7089",
    "iso4762",
    "iso10642",
    "iso1580",
    "din938",
    "en1661",
    "iso15",
    "din471",
    "iso3601",
    "iso2338",
    "din6885",
    "ipe",
    "chs",
    "spur_gear",
    "helical_gear",
    "internal_gear",
    "rack",
    "sprocket",
    "compression_spring",
    "torsion_spring",
];

/// The pixels of the picture inside `r` (points) that stand out from `ground`.
fn ink_in(
    img: &image::RgbaImage,
    origin: egui::Pos2,
    ppp: f32,
    r: egui::Rect,
    ground: [u8; 3],
) -> usize {
    let r = r.translate(-origin.to_vec2());
    let (x0, y0) = ((r.min.x * ppp) as u32 + 3, (r.min.y * ppp) as u32 + 3);
    let (x1, y1) = (
        ((r.max.x * ppp) as u32).saturating_sub(3).min(img.width()),
        ((r.max.y * ppp) as u32).saturating_sub(3).min(img.height()),
    );
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = img.get_pixel(x, y).0;
            if (0..3).any(|i| (i32::from(p[i]) - i32::from(ground[i])).abs() > 60) {
                n += 1;
            }
        }
    }
    n
}

fn walk(look: Look, dark: bool) {
    let name = look_name(look, dark);
    let t = sf_gui::theme::Tokens::of_dark(look, dark);
    let well = [t.well.r(), t.well.g(), t.well.b()];
    let mut h = window(look, dark);
    let img = picture(&mut h);
    save(&img, &format!("{name}-00-nothing"));
    for (i, id) in KINDS.iter().enumerate() {
        choose(&mut h, id);
        let k = h
            .state()
            .shell
            .catalogue
            .as_ref()
            .unwrap()
            .kinds
            .iter()
            .find(|k| k.id == *id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is listed"));
        let label = format!("Picture of {}", k.name.to_lowercase());
        // (a long form scrolls: the picture beside its table of sizes may be further down)
        h.get_by_label(&label).scroll_to_me();
        h.run_steps(4);
        let plate = h.get_by_label(&label).rect();
        let win = win_rect(&h);
        assert!(win.contains_rect(plate), "{id}: {plate:?} in {win:?}");
        // the picture is over the form, or beside the table of sizes under it
        let first = if k.generator { "Parameters" } else { "Choose" };
        let form = h.get_by_label(first).rect();
        assert!(
            plate.bottom() <= form.top() || plate.top() >= form.bottom(),
            "{id}: the picture {plate:?} does not cover {first} {form:?}"
        );
        let img = picture(&mut h);
        let ink = ink_in(&img, win.min, h.ctx.pixels_per_point(), plate, well);
        assert!(
            ink > 300,
            "{id} in {name}: the picture is drawn ({ink} pixels of ink)"
        );
        save(&img, &format!("{name}-{:02}-{id}", i + 1));
    }
    // a search that finds nothing
    h.get_by_role_and_label(Role::TextInput, "Search the catalogue")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Search the catalogue")
        .type_text("zzzz");
    h.run_steps(3);
    listed(&mut h);
    h.get_by_label("Nothing in the catalogue fits these words.");
    let img = picture(&mut h);
    save(&img, &format!("{name}-99-empty"));
}

#[test]
fn the_catalogue_in_frost_light() {
    walk(Look::Frost, false);
}

#[test]
fn the_catalogue_in_frost_dark() {
    walk(Look::Frost, true);
}

#[test]
fn the_catalogue_in_navy_light() {
    walk(Look::Navy, false);
}

#[test]
fn the_catalogue_in_navy_dark() {
    walk(Look::Navy, true);
}

#[test]
fn the_catalogue_in_rose_light() {
    walk(Look::Rose, false);
}

#[test]
fn the_catalogue_in_rose_dark() {
    walk(Look::Rose, true);
}

#[test]
fn every_look_has_its_own_picture_names() {
    let names: std::collections::BTreeSet<_> = Look::ALL
        .iter()
        .flat_map(|l| [look_name(*l, true), look_name(*l, false)])
        .collect();
    assert_eq!(names.len(), 2 * Look::ALL.len(), "{names:?}");
    assert_eq!(look_name(Look::Rose, false), "rose-light");
}

/// The read-out is shown as a table: each size a row with its name and its number in mm, the
/// proof loads a row each, the numbers of a gear a row each; a refusal stays words.
#[test]
fn the_read_out_becomes_the_rows_of_a_table() {
    use sf_gui::catalogueui::size_rows;
    let rows = size_rows(
        "In mm: pitch 1.25, across flats 13, thread length 30\nProof load by class: 8.8 21.2 kN",
    )
    .unwrap();
    let got: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|r| (r.name.as_str(), r.value.as_str(), r.said.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("Pitch", "1.25 mm", "pitch 1.25"),
            ("Across flats", "13 mm", "across flats 13"),
            ("Thread length", "30 mm", "thread length 30"),
            ("Proof load 8.8", "21.2 kN", "8.8 21.2 kN"),
        ]
    );
    // the columns of a standard's own table keep their letters
    let rows = size_rows("In mm: d 10, D 30, B 9").unwrap();
    assert_eq!(rows[1].name, "D");
    let rows = size_rows("Pitch diameter: 40 mm\nRate: 2.5 N/mm").unwrap();
    assert_eq!(rows[1].said, "Rate: 2.5 N/mm");
    assert_eq!(rows[1].value, "2.5 N/mm");
    assert!(size_rows("A module of 2.7 mm is not in the ISO 54 series.").is_none());
    assert!(size_rows("Reading the sizes...").is_none());
}

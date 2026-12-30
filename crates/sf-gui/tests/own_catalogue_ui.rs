#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Own Catalogue window used as a person uses it, with real pointer events: the ribbon
//! button pressed, the open part (a box of w x d x h = 20 x 10 x 5) added as an entry, a variant
//! added and its size and supplier data typed into the table, the table written to CSV and a
//! changed file read back, and a variant placed in an assembly. Every expected number (the CSV
//! text, the volumes w x d x h) is worked out here.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
/// The Manage tab, in both a part's and an assembly's tabs.
const MANAGE: usize = 3;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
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

fn press(h: &mut Harness<'static, App>, role: Role, label: &str) {
    let at = h.get_by_role_and_label(role, label).rect().center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

/// Click into a box, select what is there, type and press Enter.
fn type_enter(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, Role::TextInput, label);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn type_only(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, Role::TextInput, label);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-owncat-gui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1500.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    for (n, v) in [("w", 20), ("d", 10), ("h", 5)] {
        call(
            &h,
            "param.set",
            json!({"doc": doc, "name": n, "expression": v}),
        );
    }
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": doc, "kind": "box", "a": "w", "b": "d", "c": "h"}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.state_mut().shell.show_document(0);
    h.state_mut().shell.ribbon_tab = MANAGE;
    h.run_steps(3);
    (h, project)
}

fn entry(h: &Harness<'static, App>) -> Value {
    h.state()
        .shell
        .owncat
        .as_ref()
        .and_then(|w| {
            w.list["entries"]
                .as_array()
                .and_then(|l| l.iter().find(|e| e["name"] == "Block").cloned())
        })
        .unwrap_or(Value::Null)
}

fn row(h: &Harness<'static, App>, name: &str) -> Value {
    entry(h)["rows"]
        .as_array()
        .and_then(|l| l.iter().find(|r| r["name"] == name).cloned())
        .unwrap_or(Value::Null)
}

fn wait_row(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&Value) -> bool) {
    settle(h, what, |a| {
        a.shell.owncat.as_ref().is_some_and(|w| {
            !w.busy
                && w.list["entries"]
                    .as_array()
                    .and_then(|l| l.iter().find(|e| e["name"] == "Block"))
                    .is_some_and(&ok)
        })
    });
    h.run_steps(2);
}

fn find_row<'a>(e: &'a Value, name: &str) -> Option<&'a Value> {
    e["rows"].as_array()?.iter().find(|r| r["name"] == name)
}

#[test]
fn the_open_part_goes_into_the_own_catalogue_gets_variants_with_supplier_data_and_is_placed() {
    let (mut h, project) = window();
    press(&mut h, Role::Button, "Own Catalogue");
    settle(&mut h, "the list", |a| {
        a.shell.owncat.as_ref().is_some_and(|w| !w.list.is_null())
    });
    h.run_steps(2);
    // the project's catalogue is the one shown when a project is open
    assert!(!h.state().shell.owncat.as_ref().unwrap().user);

    // the open part becomes the entry Block: its three parameters are the columns
    type_only(&mut h, "New entry name", "Block");
    press(&mut h, Role::Button, "Add open part");
    wait_row(&mut h, "the entry", |e| find_row(e, "Default").is_some());
    assert_eq!(entry(&h)["columns"], json!(["w", "d", "h"]));
    assert!(project.join("catalogue/block/part.sforge").exists());

    // a variant, then its width and supplier data typed into the table
    type_only(&mut h, "New variant name", "B-40");
    press(&mut h, Role::Button, "Add variant");
    wait_row(&mut h, "the variant", |e| find_row(e, "B-40").is_some());
    type_enter(&mut h, "B-40 w", "40");
    wait_row(&mut h, "the width", |e| {
        find_row(e, "B-40").is_some_and(|r| r["values"]["w"] == "40")
    });
    type_enter(&mut h, "B-40 Vendor", "Example Ltd");
    wait_row(&mut h, "the vendor", |e| {
        find_row(e, "B-40").is_some_and(|r| r["properties"]["Vendor"] == "Example Ltd")
    });
    // a decimal comma, as a person in a comma-decimal country types it
    type_enter(&mut h, "B-40 Cost", "2,5");
    wait_row(&mut h, "the cost", |e| {
        find_row(e, "B-40").is_some_and(|r| r["properties"]["Cost"] == "2.5")
    });
    // a number that is not one is refused, said in the window, and the table keeps its value
    type_enter(&mut h, "B-40 Mass", "heavy");
    settle(&mut h, "the refusal", |a| {
        a.shell
            .owncat
            .as_ref()
            .is_some_and(|w| !w.busy && w.error.is_some())
    });
    assert!(row(&h, "B-40")["properties"].get("Mass").is_none());

    // Insert cannot be used on a part
    assert!(
        h.get_by_role_and_label(Role::Button, "Insert B-40")
            .accesskit_node()
            .is_disabled()
    );
    // the wheel over a control shows its long tip
    let at = h
        .get_by_role_and_label(Role::Button, "Export CSV")
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(3);
    middle(&mut h, at);
    h.run_steps(2);
    let (_, long) = tip("owncat:Export CSV").unwrap();
    assert!(h.query_by_label(long).is_some(), "the long tip is shown");
    h.hover_at(egui::pos2(5.0, 990.0));
    h.run_steps(3);

    // out to CSV: the text is what the standard gives for this table
    press(&mut h, Role::Button, "Export CSV");
    settle(&mut h, "the file", |_| project.join("block.csv").exists());
    let text = std::fs::read_to_string(project.join("block.csv")).unwrap();
    assert_eq!(
        text,
        "Variant,w,d,h,Vendor,ArticleNumber,Cost,Mass\r\nDefault,20,10,5,,,,\r\nB-40,40,,,Example Ltd,,2.5,\r\n"
    );
    // a changed file back in: a new variant 50 wide and 7.5 high, an article number for B-40
    std::fs::write(
        project.join("edited.csv"),
        "Variant;w;h;ArticleNumber\nB-40;40;;B40-1\nB-50;50;7,5;B50-1\n",
    )
    .unwrap();
    type_only(&mut h, "CSV file", "edited.csv");
    press(&mut h, Role::Button, "Import CSV");
    wait_row(&mut h, "the import", |e| find_row(e, "B-50").is_some());
    assert_eq!(row(&h, "B-50")["values"], json!({"w": "50", "h": "7.5"}));
    assert_eq!(row(&h, "B-40")["properties"]["ArticleNumber"], "B40-1");
    assert_eq!(row(&h, "B-40")["properties"]["Vendor"], "Example Ltd");

    // a variant taken out of the table with its x
    press(&mut h, Role::Button, "Delete variant Default");
    wait_row(&mut h, "the row gone", |e| find_row(e, "Default").is_none());

    // an assembly in front: the variants are placed with the pointer
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell.docs.iter().any(|d| d.kind == Kind::Assembly)
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.state_mut().shell.ribbon_tab = MANAGE;
    h.run_steps(3);
    press(&mut h, Role::Button, "Insert B-40");
    settle(&mut h, "B-40 in the assembly", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 1
    });
    press(&mut h, Role::Button, "Insert B-50");
    settle(&mut h, "B-50 in the assembly", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 2
    });
    let m = call(&h, "assembly.measure", json!({}));
    for (name, want) in [
        ("Block B-40:1", 40.0 * 10.0 * 5.0),
        ("Block B-50:1", 50.0 * 10.0 * 7.5),
    ] {
        let p = m["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["occurrence"] == name)
            .unwrap_or_else(|| panic!("{name} in {m}"));
        assert!(near(p["volume"].as_f64().unwrap(), want), "{name}: {p}");
    }
    // the placed file carries the supplier data as properties
    let doc =
        sf_io::sforge::read(&project.join("catalogue-parts/Block B-40.sforge"), None).unwrap();
    assert_eq!(doc.model["properties"]["Vendor"], "Example Ltd");
    assert_eq!(doc.model["properties"]["ArticleNumber"], "B40-1");
    let p = sf_core::properties::Properties::from_model(&doc.model);
    assert_eq!(p.property("Cost").unwrap().value, "2.5");
    assert_eq!(doc.model["properties"]["Title"], "Block B-40");

    press(&mut h, Role::Button, "Close Own Catalogue");
    assert!(h.state().shell.owncat.is_none());
    let _ = std::fs::remove_dir_all(&project);
}

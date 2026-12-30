//! Shared by the tests of the dialogs that moved onto the dialog shell in the P2 design-gaps work
//! (audit 2026-11-21, section 1.5 items 1, 3 and 4): a window on a real session with a part saved
//! and an assembly that has it placed, and every one of those dialogs, each with how to open it,
//! how to put it away and the id of its window, so that a test can walk them one at a time.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::{Layout, Look};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

#[track_caller]
pub fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}; the status says: {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

pub fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

/// A window (1600 x 1000) in `look`, on a session, with an assembly in front that has a box
/// placed in it and is not saved.
pub fn assembly_window(look: Look, dark: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-p2-dialogs-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let p = call(&h, "part.new", json!({}))["result"]["doc"].clone();
    let r = call(
        &h,
        "feature.add_primitive",
        json!({"doc": p, "kind": "box", "a": 20, "b": 20, "c": 20}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = call(
        &h,
        "document.save",
        json!({"doc": p, "path": "block.sforge", "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    call(&h, "document.close", json!({"doc": p, "discard": true}));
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
    let r = call(
        &h,
        "assembly.place",
        json!({"path": "block.sforge", "position": [0, 0, 0]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the component", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| !i.components.is_empty())
            && a.shell.docs[a.shell.active].modified
    });
    h.run_steps(3);
    h
}

/// The layout and the size of the interface, as Settings sets them.
pub fn set_layout(h: &mut Harness<'static, App>, layout: Layout, scale: f32) {
    h.state_mut().shell.layout = layout;
    h.state_mut().shell.ui_scale = scale;
    h.run_steps(6);
}

/// A dialog: its name in a message, how to open it, how to put it away, and its window's id.
pub struct Dialog {
    pub name: &'static str,
    pub open: fn(&mut Shell),
    pub close: fn(&mut Shell),
    pub id: fn() -> egui::Id,
}

fn active_id(s: &Shell) -> String {
    s.docs[s.active].id.clone().unwrap_or_default()
}

/// Every dialog of the P2 design-gaps work.
pub fn dialogs() -> Vec<Dialog> {
    vec![
        Dialog {
            name: "New",
            open: |s| s.new_open = true,
            close: |s| s.new_open = false,
            id: || egui::Id::new(sf_gui::documents::NEW_WINDOW),
        },
        Dialog {
            name: "Replace the file?",
            open: |s| {
                s.replace = Some((
                    "document.save".into(),
                    json!({"path": "block.sforge", "doc": active_id(s)}),
                ));
            },
            close: |s| s.replace = None,
            id: || egui::Id::new(sf_gui::documents::REPLACE_TITLE),
        },
        Dialog {
            name: "Close without saving?",
            open: |s| s.confirm_close = Some(active_id(s)),
            close: |s| s.confirm_close = None,
            id: || egui::Id::new(sf_gui::documents::CLOSE_TITLE),
        },
        Dialog {
            name: "This file has rules",
            open: |s| s.trust = Some(active_id(s)),
            close: |s| s.trust = None,
            id: || egui::Id::new(sf_gui::documents::TRUST_TITLE),
        },
        Dialog {
            name: "Save changes?",
            open: |s| s.quitting = Some(sf_gui::quitprompt::Quitting::default()),
            close: |s| s.quitting = None,
            id: || egui::Id::new("quit-save-changes"),
        },
        Dialog {
            name: "Recover documents",
            open: |s| {
                s.autosave.recover = Some(sf_gui::autosave::Recover {
                    scan: sf_gui::recovery::Scan::default(),
                    picked: vec![],
                    sent: vec![],
                    failed: vec![],
                    answered: false,
                });
            },
            close: |s| s.autosave.recover = None,
            id: || egui::Id::new("recover-documents"),
        },
        Dialog {
            name: "Part Family",
            open: |s| {
                s.family = Some(sf_gui::partfamily::FamilyForm {
                    columns: vec!["width".into()],
                    rows: vec![("Small".into(), vec!["10".into()])],
                    active: Some("Small".into()),
                    parameters: vec![("width".into(), "10".into())],
                    error: None,
                    loaded: true,
                    pending: None,
                    ..Default::default()
                });
            },
            close: |s| s.family = None,
            id: || egui::Id::new("Part Family"),
        },
        Dialog {
            name: "Multi-value parameter",
            open: |s| {
                s.param_win.kind = Some(sf_gui::paramwin::Kind::Multi);
                s.param_win.values = vec!["1".into(), "2".into()];
            },
            close: |s| s.param_win.kind = None,
            id: || egui::Id::new(("param_win", "Multi-value parameter")),
        },
        Dialog {
            name: "Document properties",
            open: |s| {
                s.param_win.kind = Some(sf_gui::paramwin::Kind::Properties);
                s.param_win.properties = vec![("Supplier".into(), "Acme".into())];
            },
            close: |s| s.param_win.kind = None,
            id: || egui::Id::new(("param_win", "Document properties")),
        },
        Dialog {
            name: "Drive",
            open: |s| s.drive_open(None),
            close: |s| s.asm_more.drive = None,
            id: || egui::Id::new("Drive"),
        },
        Dialog {
            name: "Pattern of a component",
            open: |s| {
                s.ops_button("Pattern");
            },
            close: |s| s.ops.win = None,
            id: || egui::Id::new(sf_gui::assemblyops::WINDOW),
        },
        Dialog {
            name: "Bill of materials",
            open: |s| {
                s.bom = Some(vec![json!({
                    "item": 1, "quantity": 1, "part_number": "block",
                    "description": "", "material": "", "mass_g": null
                })]);
            },
            close: |s| s.bom = None,
            id: || egui::Id::new(sf_gui::assemblyui::BOM_TITLE),
        },
        Dialog {
            name: "Interference",
            open: |s| s.overlaps = Some((2, vec![("block:1".into(), "block:2".into(), 12.5)])),
            close: |s| s.overlaps = None,
            id: || egui::Id::new("Interference"),
        },
    ]
}

/// Opens `d` and steps until its window is there; gives its rectangle.
#[track_caller]
pub fn open(h: &mut Harness<'static, App>, d: &Dialog) -> egui::Rect {
    (d.open)(&mut h.state_mut().shell);
    let id = (d.id)();
    let t = Instant::now();
    let layer = egui::LayerId::new(egui::Order::Middle, id);
    loop {
        h.step();
        if h.ctx.memory(|m| m.areas().visible_last_frame(&layer)) {
            if d.name == "Bill of materials" {
                // the list and its warnings come after the window, which then grows
                settle(h, "the list of the bill of materials", |a| {
                    a.shell.bom_view.table.is_some()
                });
            }
            h.run_steps(4);
            return h.ctx.memory(|m| m.area_rect(id)).expect("its rectangle");
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the {} window did not open; the status says: {}",
            d.name,
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Puts `d` away again.
pub fn close(h: &mut Harness<'static, App>, d: &Dialog) {
    (d.close)(&mut h.state_mut().shell);
    h.run_steps(4);
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Holding tabs in the G-code of a cutting sheet. The expectations are worked out by hand: on an
//! outline of length L, n tabs of width w are centred (k + 1/2) / n of the way round, so tab k
//! covers [(k + 1/2) L / n - w / 2, (k + 1/2) L / n + w / 2] counted along the cut from where it
//! starts; below the tab's top the cutter stays above it over that length and nowhere else. The
//! disc is 23 mm in radius at the cutter's centre (20 + 3), so L = 2 pi 23, and its cut starts at
//! angle 0 and runs clockwise (G2).

mod gcode_reader;

use std::f64::consts::TAU;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_cam::sheetcode::tab_spans;
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

struct Rig {
    r: Rc<CommandRegistry>,
    s: Session,
}

impl Rig {
    fn new(label: &str) -> Rig {
        sf_kernel::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_cam::commands::register(&mut r);
        let r = Rc::new(r);
        let dir = std::env::temp_dir().join(format!("sf-tabs-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new();
        s.project_dir = Some(dir);
        s.attach_registry(Rc::clone(&r));
        Rig { r, s }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn err(&mut self, name: &str, args: Value) -> String {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        v["error"]["message"].as_str().unwrap().to_owned()
    }
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// A disc 40 across, 3 thick, with a hole 10 across, on a 100 x 80 x 3 sheet, a 6 mm cutter.
fn disc_on_a_sheet(rig: &mut Rig, plunge: bool) -> Value {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 3}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 3, "operation": "cut"}),
    );
    rig.ok("document.save", json!({"path": "disc", "overwrite": true}));
    let sheet = rig.ok("cam.new", json!({}))["doc"].clone();
    rig.ok(
        "cam.set_sheet",
        json!({"doc": sheet, "width": 100, "height": 80, "thickness": 3, "margin": 10}),
    );
    rig.ok(
        "cam.set_tool",
        json!({"doc": sheet, "diameter": 6, "lead_length": 0, "plunge": plunge}),
    );
    rig.ok(
        "cam.add_part",
        json!({"doc": sheet, "path": "disc.sforge", "position": [50, 40]}),
    );
    sheet
}

const L: f64 = TAU * 23.0;

#[test]
fn tabs_are_centred_a_half_step_in_and_never_crowd_the_start_or_the_end() {
    let s = tab_spans(L, 3, 6.0);
    assert_eq!(s.len(), 3);
    for (k, (a, b)) in s.iter().enumerate() {
        let mid = (k as f64 + 0.5) / 3.0 * L;
        assert!(
            near(*a, mid - 3.0, 1e-9) && near(*b, mid + 3.0, 1e-9),
            "{k}"
        );
    }
    // none asked for, a width that is nothing, an outline that is nothing
    assert!(tab_spans(L, 0, 6.0).is_empty());
    assert!(tab_spans(L, 3, 0.0).is_empty());
    assert!(tab_spans(0.0, 3, 6.0).is_empty());
    // not room for five tabs of 6 in 40 mm with as much free as tab: floor(40 / 12) = 3
    let few = tab_spans(40.0, 5, 6.0);
    assert_eq!(few.len(), 3);
    // room for exactly one on 12 mm; none on 11.9
    assert_eq!(tab_spans(12.0, 4, 6.0), vec![(3.0, 9.0)]);
    assert!(tab_spans(11.9, 4, 6.0).is_empty());
    // always apart from each other and from the start and the end of the cut
    for (len, n, w) in [(144.5, 7, 5.0), (60.0, 3, 9.0), (300.0, 12, 10.0)] {
        let s = tab_spans(len, n, w);
        assert!(!s.is_empty());
        assert!(s[0].0 > 0.0 && s.last().unwrap().1 < len);
        for p in s.windows(2) {
            assert!(p[1].0 - p[0].1 >= w - 1e-9, "{p:?}");
        }
    }
}

/// Where a move of the outline is, counted along the cut from the start of the circle: the
/// distance of its start, and its length.
fn along(m: &gcode_reader::Mv) -> (f64, f64) {
    let a = (m.from[1] - 40.0).atan2(m.from[0] - 50.0);
    let s = (-a).rem_euclid(TAU) * 23.0;
    (s, gcode_reader::length(m))
}

fn outline_moves(text: &str) -> Vec<gcode_reader::Mv> {
    gcode_reader::run(text, sf_cam::mill::program::PECK_CLEAR)
        .moves
        .into_iter()
        .filter(|m| !m.rapid && m.arc.is_some_and(|(c, _)| near(c[0], 50.0, 1e-6)))
        .filter(|m| near((m.from[0] - 50.0).hypot(m.from[1] - 40.0), 23.0, 1e-3))
        .collect()
}

#[test]
fn the_cutter_stays_at_the_tab_height_over_each_tab_and_at_the_bottom_everywhere_else() {
    let mut rig = Rig::new("plunge");
    let sheet = disc_on_a_sheet(&mut rig, true);
    let out = rig.ok(
        "cam.sheet_post",
        json!({"doc": sheet, "tabs": 3, "tab_width": 6, "tab_height": 1}),
    );
    let text = out["text"].as_str().unwrap();
    // the tabs keep 1 mm of the 3: the cutter rises to -(3 - 1) = -2; the bottom is -3.2
    assert!(near(f(&out["tabs"]["z"]), -2.0, 1e-12));
    let spans = tab_spans(L, 3, 6.0);
    let facts = &out["tabs"]["cuts"];
    assert_eq!(
        facts.as_array().unwrap().len(),
        1,
        "only the outline has tabs"
    );
    assert_eq!(facts[0]["count"], 3);
    for (k, (a, b)) in spans.iter().enumerate() {
        assert!(near(f(&facts[0]["spans"][k][0]), *a, 1e-9));
        assert!(near(f(&facts[0]["spans"][k][1]), *b, 1e-9));
    }
    let moves = outline_moves(text);
    let (mut at_tab, mut at_bottom) = (0.0, 0.0);
    for m in &moves {
        let (s0, len) = along(m);
        assert!(near(m.from[2], m.to[2], 1e-9), "an arc stays level: {m:?}");
        let inside = spans
            .iter()
            .any(|(a, b)| s0 > a - 1e-2 && s0 + len < b + 1e-2);
        if near(m.to[2], -2.0, 1e-9) {
            assert!(inside, "a piece at the tab height outside a tab: {m:?}");
            at_tab += len;
        } else {
            assert!(near(m.to[2], -3.2, 1e-9), "{m:?}");
            // at the bottom, clear of every tab
            for (a, b) in &spans {
                assert!(s0 + len <= a + 1e-2 || s0 >= b - 1e-2, "{m:?} in a tab");
            }
            at_bottom += len;
        }
    }
    assert!(near(at_tab, 18.0, 5e-3), "{at_tab}");
    assert!(near(at_bottom, L - 18.0, 5e-3), "{at_bottom}");
    // the hole has no tabs: its cut stays at the bottom the whole way round
    let read = gcode_reader::run(text, sf_cam::mill::program::PECK_CLEAR);
    for m in read.moves.iter().filter(|m| !m.rapid && m.arc.is_some()) {
        let r = (m.from[0] - 50.0).hypot(m.from[1] - 40.0);
        if near(r, 2.0, 1e-3) {
            assert!(near(m.to[2], -3.2, 1e-9), "{m:?}");
        }
    }
    // the rises and the drops are straight up and down, at the ends of the tabs
    let verticals: Vec<_> = read
        .moves
        .iter()
        .filter(|m| {
            !m.rapid
                && (m.from[0] - m.to[0]).abs() + (m.from[1] - m.to[1]).abs() < 1e-9
                && (near(m.from[2], -2.0, 1e-9) || near(m.to[2], -2.0, 1e-9))
                && near((m.from[0] - 50.0).hypot(m.from[1] - 40.0), 23.0, 1e-3)
        })
        .collect();
    assert_eq!(verticals.len(), 6, "a rise and a drop for each tab");
    let ends: Vec<f64> = spans.iter().flat_map(|(a, b)| [*a, *b]).collect();
    for v in verticals {
        let a = (v.from[1] - 40.0).atan2(v.from[0] - 50.0);
        let s = (-a).rem_euclid(TAU) * 23.0;
        assert!(ends.iter().any(|e| near(*e, s, 1e-2)), "{v:?} at {s}");
    }
}

#[test]
fn only_the_levels_below_the_tab_height_keep_clear_of_the_tabs() {
    let mut rig = Rig::new("levels");
    let sheet = disc_on_a_sheet(&mut rig, true);
    // levels -1, -2, -3, -3.2: the first two are not below the tab's top (-2), the others are
    let out = rig.ok(
        "cam.sheet_post",
        json!({"doc": sheet, "tabs": 2, "tab_width": 10, "stepdown": 1, "tab_height": 1}),
    );
    assert_eq!(out["levels"], json!([-1.0, -2.0, -3.0, -3.2]));
    let spans = tab_spans(L, 2, 10.0);
    let moves = outline_moves(out["text"].as_str().unwrap());
    let mut full = std::collections::BTreeMap::<i64, f64>::new();
    for m in &moves {
        let (s0, len) = along(m);
        let z = m.to[2];
        *full.entry((z * 10.0).round() as i64).or_default() += len;
        if z < -2.0 - 1e-9 {
            for (a, b) in &spans {
                assert!(s0 + len <= a + 1e-2 || s0 >= b - 1e-2, "{m:?} cuts a tab");
            }
        }
    }
    // the levels at -1 and -2 go all the way round; the levels at -3 and -3.2 lack the tabs, and
    // the tabs are walked along at -2 as well (a second time there)
    assert!(near(full[&-10], L, 5e-3));
    assert!(near(full[&-30], L - 20.0, 5e-3), "{full:?}");
    assert!(near(full[&-32], L - 20.0, 5e-3), "{full:?}");
    assert!(near(full[&-20], L + 40.0, 5e-3), "{full:?}");
}

#[test]
fn a_cutter_that_cannot_plunge_comes_down_before_the_first_tab_or_the_program_is_refused() {
    let mut rig = Rig::new("ramp");
    let sheet = disc_on_a_sheet(&mut rig, false);
    // 3.7 mm down at 3 degrees takes 70.6 mm; the first tab of three starts at L / 6 - 3 = 21.1
    let m = rig.err(
        "cam.sheet_post",
        json!({"doc": sheet, "tabs": 3, "tab_width": 6}),
    );
    assert!(m.contains("first tab"), "{m}");
    // at 15 degrees it takes 13.8 mm: it comes down in front of the first tab
    let out = rig.ok(
        "cam.sheet_post",
        json!({"doc": sheet, "tabs": 3, "tab_width": 6, "entry_angle": 15}),
    );
    let spans = tab_spans(L, 3, 6.0);
    let text = out["text"].as_str().unwrap();
    let read = gcode_reader::run(text, sf_cam::mill::program::PECK_CLEAR);
    // level arcs of the outline round the disc: the tab pieces at -2 add up to 3 x 6; nothing at
    // the bottom is inside a tab
    let mut at_tab = 0.0;
    for m in read.moves.iter().filter(|m| {
        !m.rapid
            && m.arc.is_some()
            && near((m.from[0] - 50.0).hypot(m.from[1] - 40.0), 23.0, 1e-3)
            && near(m.from[2], m.to[2], 1e-9)
    }) {
        // the loop was started at the end of the way down: the distance along the cut is counted
        // from the start of the circle all the same
        let (s0, len) = along(m);
        if near(m.to[2], -2.0, 1e-9) {
            at_tab += len;
        } else if near(m.to[2], -3.2, 1e-9) {
            for (a, b) in &spans {
                assert!(s0 + len <= a + 1e-2 || s0 >= b - 1e-2, "{m:?} cuts a tab");
            }
        }
    }
    assert!(near(at_tab, 18.0, 5e-3), "{at_tab}");
}

#[test]
fn the_tab_fields_are_checked_and_the_header_says_there_are_tabs() {
    let mut rig = Rig::new("fields");
    let sheet = disc_on_a_sheet(&mut rig, true);
    for (args, want) in [
        (json!({"tabs": 2, "tab_height": 3}), "tab height"),
        (json!({"tabs": 2, "tab_height": 0}), "tab height"),
        (json!({"tabs": 2, "tab_width": 0}), "tab width"),
        (json!({"tabs": 65}), "at most 64"),
    ] {
        let mut a = args.clone();
        a["doc"] = sheet.clone();
        let m = rig.err("cam.sheet_post", a);
        assert!(m.contains(want), "{args}: {m}");
    }
    // with none asked for the fields are not looked at
    rig.ok("cam.sheet_post", json!({"doc": sheet, "tab_height": 99}));
    let out = rig.ok(
        "cam.sheet_post",
        json!({"doc": sheet, "tabs": 2, "tab_width": 8, "tab_height": 1.5}),
    );
    let text = out["text"].as_str().unwrap();
    assert!(
        text.contains("Holding tabs: 2 per outline, 8 mm long, 1.5 mm high"),
        "{text}"
    );
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

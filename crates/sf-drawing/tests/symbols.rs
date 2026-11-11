#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Surface texture, weld, edge, datum and tolerance symbols: called the way an agent calls them,
//! on a 60 x 40 x 10 plate seen from the top at scale 1 and put at (200, 150) on the sheet, so it
//! fills x 170..230, y 130..170 and a point `[u, v]` of the view is the sheet's (200 + u, 150 + v).
//! What is drawn is checked against numbers worked out here from the sizes the standards give
//! (the text is 3.5 high; a cell of a tolerance frame is twice that; the long leg of the surface
//! symbol is three times it), not against what the painter says.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::{Item, Scene, text_width};

const H: f64 = 3.5;
const INK: &str = "#101010";

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-symbols-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        Bench { r, s, dir }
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
        format!(
            "{} {}",
            v["error"]["message"].as_str().unwrap_or(""),
            v["error"]["hint"].as_str().unwrap_or("")
        )
    }

    /// The plate, seen from the top at scale 1. Gives the view's id.
    fn plate_view(&mut self) -> i64 {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
        );
        self.ok(
            "document.save",
            json!({"path": "plate.sforge", "overwrite": true}),
        );
        self.ok("drawing.new", json!({"title": "Plate"}));
        self.ok(
            "drawing.add_view",
            json!({"kind": "base", "file": "plate.sforge", "orientation": "top",
                   "scale": 1.0, "at": [200, 150]}),
        )["view"]
            .as_i64()
            .unwrap()
    }

    fn scene(&mut self) -> Scene {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }

    fn notes(&mut self) -> Vec<Value> {
        self.ok("drawing.info", json!({}))["sheets"][0]["annotations"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn svg(&mut self, name: &str) -> String {
        self.ok(
            "drawing.export_svg",
            json!({"path": name, "overwrite": true}),
        );
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

type Pt = (f64, f64);

fn same(a: Pt, b: Pt) -> bool {
    near(a.0, b.0) && near(a.1, b.1)
}

fn has_line(scene: &Scene, a: Pt, b: Pt) -> bool {
    scene.items.iter().any(|i| match i {
        Item::Line { a: p, b: q, pen } if pen.colour == INK => {
            (same(*p, a) && same(*q, b)) || (same(*p, b) && same(*q, a))
        }
        _ => false,
    })
}

/// A polygon or path with these corners in this order (or reversed).
fn has_outline(scene: &Scene, corners: &[Pt], filled: Option<bool>) -> bool {
    scene.items.iter().any(|i| {
        let (pts, brush) = match i {
            Item::Polygon { points, brush, .. } => (points, brush),
            Item::Path { points, brush, .. } => (points, brush),
            _ => return false,
        };
        if let Some(f) = filled
            && brush.is_some() != f
        {
            return false;
        }
        let forward =
            pts.len() == corners.len() && pts.iter().zip(corners).all(|(a, b)| same(*a, *b));
        let backward =
            pts.len() == corners.len() && pts.iter().rev().zip(corners).all(|(a, b)| same(*a, *b));
        forward || backward
    })
}

fn has_circle(scene: &Scene, c: Pt, r: f64) -> bool {
    scene.items.iter().any(|i| {
        matches!(i, Item::Ellipse { centre, rx, ry, .. }
            if same(*centre, c) && near(*rx, r) && near(*ry, r))
    })
}

fn has_text(scene: &Scene, text: &str, at: Pt, height: f64) -> bool {
    scene.items.iter().any(|i| {
        matches!(i, Item::Text { text: t, at: p, height: h, .. }
            if t == text && same(*p, at) && near(*h, height))
    })
}

fn tw(text: &str) -> f64 {
    text_width(text, H, false)
}

/// Half the width of the check mark: its legs are at 60 degrees to the surface.
fn leg_run(rise: f64) -> f64 {
    rise / 60.0_f64.to_radians().tan()
}

// ------------------------------------------------------------------ surface texture

#[test]
fn a_machining_symbol_is_a_triangle_with_a_line_that_carries_the_roughness() {
    let mut b = Bench::new("surface");
    let view = b.plate_view();
    // 0.5 mm off the top edge: it is put on the edge, (0, 20) on the view, the sheet's (200, 170)
    let r = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.5], "kind": "machining_required", "ra": 1.6}),
    );
    assert!(near(r["at"][1].as_f64().unwrap(), 20.0), "{r}");
    assert_eq!(r["edge"]["angle"].as_f64().unwrap().round(), 0.0, "{r}");
    let scene = b.scene();
    let long = 3.0 * H;
    let run = leg_run(long);
    let (left, right) = ((200.0 - run, 170.0 + long), (200.0 + run, 170.0 + long));
    assert!(has_line(&scene, (200.0, 170.0), left));
    assert!(has_line(&scene, (200.0, 170.0), right));
    assert!(has_line(&scene, left, right), "the triangle is closed");
    // the line on the long leg carries the words and is as long as they are, plus a text height
    let bar = (tw("Ra 1.6") + H).max(2.5 * H);
    assert!(has_line(&scene, right, (right.0 + bar, right.1)));
    assert!(has_text(
        &scene,
        "Ra 1.6",
        (right.0 + 0.5 * H, right.1 + 0.4 * H),
        H
    ));
    // it is a note of its own kind, with what it says
    let notes = b.notes();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["kind"], "surface_texture");
    assert_eq!(notes[0]["caption"], "Machined Ra 1.6");
}

#[test]
fn a_basic_symbol_has_a_short_left_leg_and_a_prohibited_one_a_circle() {
    let mut b = Bench::new("surface2");
    let view = b.plate_view();
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "kind": "basic"}),
    );
    let scene = b.scene();
    let short = 1.5 * H;
    assert!(has_line(
        &scene,
        (200.0, 170.0),
        (200.0 - leg_run(short), 170.0 + short)
    ));
    // no closing line between the legs: the left leg ends lower than the right one
    assert!(!has_line(
        &scene,
        (200.0 - leg_run(short), 170.0 + short),
        (200.0 + leg_run(3.0 * H), 170.0 + short)
    ));
    // a second one, prohibited: the circle is inscribed in the triangle: a third of its height
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [-20.0, 20.0], "kind": "machining_prohibited"}),
    );
    let scene = b.scene();
    let long = 3.0 * H;
    assert!(has_circle(
        &scene,
        (180.0, 170.0 + long - long / 3.0),
        long / 3.0
    ));
}

#[test]
fn lay_allowance_method_and_all_round_are_drawn() {
    let mut b = Bench::new("surface3");
    let view = b.plate_view();
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "ra": "3.2", "lay": "=", "allowance": 0.5,
               "method": "ground", "all_around": true}),
    );
    let scene = b.scene();
    let long = 3.0 * H;
    let x = 200.0 + leg_run(long);
    let y = 170.0 + long;
    // the circle on the corner, the roughness on the first line over the bar and the method
    // on the next
    assert!(has_circle(&scene, (x, y), 0.6 * H));
    assert!(has_text(&scene, "Ra 3.2", (x + 0.5 * H, y + 0.4 * H), H));
    assert!(has_text(
        &scene,
        "ground",
        (x + 0.5 * H, y + 0.4 * H + 1.4 * H),
        H
    ));
    // under the bar: the lay (two short lines) and then the allowance in brackets
    let low = y - 1.5 * H;
    let lx = x + 0.5 * H + 0.6 * H;
    assert!(has_line(
        &scene,
        (lx - 0.5 * H, low + 0.25 * H),
        (lx + 0.5 * H, low + 0.25 * H)
    ));
    assert!(has_line(
        &scene,
        (lx - 0.5 * H, low - 0.25 * H),
        (lx + 0.5 * H, low - 0.25 * H)
    ));
    assert!(has_text(&scene, "(0.5)", (x + 0.5 * H + 2.0 * H, low), H));
}

#[test]
fn on_a_vertical_edge_the_symbol_stands_on_its_side_and_flip_puts_it_the_other_way() {
    let mut b = Bench::new("surface4");
    let view = b.plate_view();
    // the left edge is x = -30 on the view, 170 on the sheet; the long leg turns to point right
    let r = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [-30.3, 3.0]}),
    );
    assert_eq!(r["edge"]["angle"].as_f64().unwrap().round(), 90.0, "{r}");
    let long = 3.0 * H;
    let run = leg_run(long);
    let apex = (170.0, 153.0);
    // a quarter turn the other way: (x, y) becomes (y, -x)
    assert!(has_line(&b.scene(), apex, (apex.0 + long, apex.1 - run)));
    let r2 = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [-30.0, -5.0], "flip": true}),
    );
    assert!(near(r2["at"][0].as_f64().unwrap(), -30.0), "{r2}");
    let apex2 = (170.0, 145.0);
    assert!(has_line(&b.scene(), apex2, (apex2.0 - long, apex2.1 + run)));
}

#[test]
fn a_point_far_from_every_edge_is_refused_unless_it_is_free() {
    let mut b = Bench::new("surface5");
    let view = b.plate_view();
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 0.0]}),
    );
    assert!(e.contains("no drawn edge within 4 mm"), "{e}");
    assert!(e.contains("free"), "{e}");
    let r = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 0.0], "free": true}),
    );
    assert!(r["edge"].is_null(), "{r}");
    assert!(near(r["at"][1].as_f64().unwrap(), 0.0));
}

#[test]
fn surface_texture_mistakes_are_said_in_plain_words() {
    let mut b = Bench::new("surface6");
    let view = b.plate_view();
    let at = json!([0.0, 20.0]);
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": at, "kind": "shiny"}),
    );
    assert!(
        e.contains("machining_required") && e.contains("shiny"),
        "{e}"
    );
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": at, "ra": -1}),
    );
    assert!(e.contains("above zero"), "{e}");
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": at, "lay": "zigzag"}),
    );
    assert!(e.contains("lay"), "{e}");
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": at, "kind": "machining_prohibited", "allowance": 1}),
    );
    assert!(e.contains("no machining allowance"), "{e}");
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": at, "quarter_turns": 7}),
    );
    assert!(e.contains("quarter_turns"), "{e}");
    assert!(b.notes().is_empty(), "nothing was added");
}

// ------------------------------------------------------------------ welds

/// The length of the reference line for a fillet weld on the arrow side with these words.
fn reference_length(size: &str, run: &str, tail: &str) -> f64 {
    let rows = tw(size)
        + 0.5 * H
        + H
        + if run.is_empty() {
            0.0
        } else {
            0.5 * H + tw(run)
        };
    let words = if tail.is_empty() {
        0.0
    } else {
        1.2 * H + 0.5 * H + tw(tail)
    };
    (2.0 * H + rows + H + words).max(8.0 * H)
}

#[test]
fn a_fillet_weld_hangs_below_the_reference_line_with_its_size_and_length() {
    let mut b = Bench::new("weld");
    let view = b.plate_view();
    let r = b.ok(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.2],
               "arrow_side": {"kind": "fillet", "size": "a5", "length": 100}}),
    );
    assert!(near(r["at"][1].as_f64().unwrap(), 20.0), "{r}");
    let scene = b.scene();
    // the arrow runs from the joint (200, 170) to the start of the line, 14 across and 10 up
    let start = (214.0, 180.0);
    assert!(has_line(&scene, (200.0, 170.0), start));
    let rl = reference_length("a5", "100", "");
    assert!(has_line(&scene, start, (start.0 + rl, start.1)));
    // the triangle: upright leg on the left, hanging one text height below the line
    let xs = start.0 + 2.0 * H + tw("a5") + 0.5 * H;
    assert!(has_outline(
        &scene,
        &[(xs, 180.0), (xs, 180.0 - H), (xs + H, 180.0)],
        Some(false)
    ));
    assert!(has_text(
        &scene,
        "a5",
        (start.0 + 2.0 * H, 180.0 - 0.9 * H),
        H
    ));
    assert!(has_text(
        &scene,
        "100",
        (xs + H + 0.5 * H, 180.0 - 0.9 * H),
        H
    ));
}

#[test]
fn the_other_side_goes_above_the_line_and_a_row_of_welds_says_how_many_how_long_and_how_far() {
    let mut b = Bench::new("weld2");
    let view = b.plate_view();
    b.ok(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.0],
               "other_side": {"kind": "v", "length": 50, "pitch": 80, "count": 3}}),
    );
    let scene = b.scene();
    let xs = 214.0 + 2.0 * H;
    // a V on top of the line: open to the line, point up
    assert!(has_outline(
        &scene,
        &[(xs, 180.0), (xs + 0.5 * H, 180.0 + H), (xs + H, 180.0)],
        None
    ));
    // 3 welds of 50, 80 apart
    assert!(has_text(
        &scene,
        "3x50(80)",
        (xs + H + 0.5 * H, 180.0 + 0.1 * H),
        H
    ));
}

#[test]
fn all_round_field_and_tail_are_drawn_and_a_negative_offset_runs_the_line_left() {
    let mut b = Bench::new("weld3");
    let view = b.plate_view();
    b.ok(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.0], "offset": [-14.0, 10.0],
               "arrow_side": {"kind": "fillet", "size": "a4"},
               "all_around": true, "field": true, "tail": "111"}),
    );
    let scene = b.scene();
    let start = (186.0, 180.0);
    // the line runs left, so the circle, the flag and the symbol are about the start
    assert!(has_circle(&scene, start, 0.8 * H));
    assert!(has_line(&scene, start, (start.0, start.1 + 2.2 * H)));
    assert!(has_outline(
        &scene,
        &[
            (start.0, start.1 + 2.2 * H),
            (start.0 - 1.4 * H, start.1 + 1.7 * H),
            (start.0, start.1 + 1.2 * H)
        ],
        Some(true)
    ));
    let rl = reference_length("a4", "", "111");
    assert!(has_line(&scene, start, (start.0 - rl, start.1)));
    // the tail is a fork at the far end, and its words read left to right
    let end = start.0 - rl;
    assert!(has_outline(
        &scene,
        &[
            (end - 1.2 * H, 180.0 + H),
            (end, 180.0),
            (end - 1.2 * H, 180.0 - H)
        ],
        None
    ));
    // the fillet keeps its upright leg on the left even though the line runs left
    let right_edge = start.0 - (2.0 * H + tw("a4") + 0.5 * H);
    let left_edge = right_edge - H;
    assert!(has_outline(
        &scene,
        &[
            (left_edge, 180.0),
            (left_edge, 180.0 - H),
            (right_edge, 180.0)
        ],
        Some(false)
    ));
}

#[test]
fn every_kind_of_weld_draws_something_different_and_mistakes_are_refused() {
    let mut b = Bench::new("weld4");
    let view = b.plate_view();
    let mut sizes = Vec::new();
    for kind in ["fillet", "square", "v", "bevel", "u", "j"] {
        let before = b.scene().items.len();
        b.ok(
            "drawing.add_weld_symbol",
            json!({"view": view, "at": [0.0, 20.0], "arrow_side": {"kind": kind}}),
        );
        sizes.push(b.scene().items.len() - before);
        b.ok("session.undo", json!({}));
    }
    assert!(sizes.iter().all(|n| *n >= 3), "{sizes:?}");
    let e = b.err(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.0]}),
    );
    assert!(e.contains("needs a weld"), "{e}");
    let e = b.err(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.0], "arrow_side": {"kind": "zigzag"}}),
    );
    assert!(e.contains("fillet") && e.contains("zigzag"), "{e}");
    let e = b.err(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.0], "arrow_side": {"kind": "fillet", "pitch": 50}}),
    );
    assert!(e.contains("pitch needs the `length`"), "{e}");
}

// ------------------------------------------------------------------ edges

#[test]
fn an_edge_symbol_is_a_corner_with_a_signed_figure() {
    let mut b = Bench::new("edge");
    let view = b.plate_view();
    for (kind, figure) in [("burr", "+0.3"), ("break", "-0.3"), ("either", "\u{b1}0.3")] {
        b.ok(
            "drawing.add_edge_symbol",
            json!({"view": view, "at": [10.0, 20.0], "kind": kind, "size": 0.3}),
        );
        let scene = b.scene();
        // the corner at the end of the leader (8 across, 8 up): two arms 2 text heights long
        let s = (218.0, 178.0);
        assert!(has_outline(
            &scene,
            &[(s.0 + 2.0 * H, s.1), s, (s.0, s.1 + 2.0 * H)],
            None
        ));
        assert!(has_text(
            &scene,
            figure,
            (s.0 + 2.0 * H + 0.4 * H, s.1 - 0.35 * H),
            H
        ));
        b.ok("session.undo", json!({}));
    }
    // inside the part the corner opens the other way and the figure stands on its left
    b.ok(
        "drawing.add_edge_symbol",
        json!({"view": view, "at": [10.0, 20.0], "size": 0.5, "internal": true}),
    );
    let scene = b.scene();
    let s = (218.0, 178.0);
    assert!(has_outline(
        &scene,
        &[(s.0 - 2.0 * H, s.1), s, (s.0, s.1 - 2.0 * H)],
        None
    ));
    let e = b.err(
        "drawing.add_edge_symbol",
        json!({"view": view, "at": [10.0, 20.0], "kind": "rough"}),
    );
    assert!(e.contains("burr") && e.contains("rough"), "{e}");
    let e = b.err(
        "drawing.add_edge_symbol",
        json!({"view": view, "at": [10.0, 20.0], "size": 0}),
    );
    assert!(e.contains("above zero"), "{e}");
}

// ------------------------------------------------------------------ tolerance frames

fn frame_widths(zone: &str, modifier: bool, datums: &[(&str, bool)]) -> Vec<f64> {
    let cell = 2.0 * H;
    let room = 0.3 * H + 1.4 * H;
    let mut w = vec![cell];
    w.push((tw(zone) + H + if modifier { room } else { 0.0 }).max(cell));
    for (letters, m) in datums {
        w.push((tw(letters) + H + if *m { room } else { 0.0 }).max(cell));
    }
    w
}

#[test]
fn a_frame_is_as_wide_as_its_cells_and_each_cell_has_its_words() {
    let mut b = Bench::new("gdt");
    let view = b.plate_view();
    b.ok(
        "drawing.add_datum",
        json!({"view": view, "at": [-30.0, 0.0], "letter": "A"}),
    );
    b.ok(
        "drawing.add_datum",
        json!({"view": view, "at": [0.0, -20.0], "letter": "B"}),
    );
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "position", "zone": 0.1,
               "diameter": true, "modifier": "M", "datums": ["A", "B(M)"]}),
    );
    assert!(r["text"].as_str().unwrap().contains("Position"), "{r}");
    let scene = b.scene();
    let widths = frame_widths("\u{d8}0.1", true, &[("A", false), ("B", true)]);
    let total: f64 = widths.iter().sum();
    // left edge at the end of the leader (10 across, 8 up from the edge point (200, 170))
    let (x0, ym) = (210.0, 178.0);
    let cell = 2.0 * H;
    assert!(has_outline(
        &scene,
        &[
            (x0, ym - cell / 2.0),
            (x0 + total, ym - cell / 2.0),
            (x0 + total, ym + cell / 2.0),
            (x0, ym + cell / 2.0)
        ],
        Some(false)
    ));
    let mut x = x0;
    for w in &widths[..widths.len() - 1] {
        x += w;
        assert!(
            has_line(&scene, (x, ym - cell / 2.0), (x, ym + cell / 2.0)),
            "divider at {x}"
        );
    }
    // the words: the zone with its diameter sign, the datum letters
    assert!(has_text(
        &scene,
        "\u{d8}0.1",
        (x0 + widths[0] + 0.5 * H, ym - 0.5 * H),
        H
    ));
    let after_zone = x0 + widths[0] + widths[1];
    assert!(has_text(
        &scene,
        "A",
        (after_zone + 0.5 * H, ym - 0.5 * H),
        H
    ));
    assert!(has_text(
        &scene,
        "B",
        (after_zone + widths[2] + 0.5 * H, ym - 0.5 * H),
        H
    ));
    // the material condition: a circle round an M, after the zone's words
    let mx = x0 + widths[0] + 0.5 * H + tw("\u{d8}0.1") + 0.3 * H + 0.7 * H;
    assert!(has_circle(&scene, (mx, ym), 0.7 * H));
    assert!(has_text(&scene, "M", (mx, ym - 0.4 * H * 0.8), 0.8 * H));
    // the symbol: a circle with a cross, in the first cell, 0.65 of 0.3 cells across
    let r0 = 0.3 * cell;
    assert!(has_circle(&scene, (x0 + cell / 2.0, ym), 0.65 * r0));
    assert!(has_line(
        &scene,
        (x0 + cell / 2.0 - r0, ym),
        (x0 + cell / 2.0 + r0, ym)
    ));
    // the leader from the edge to the frame
    assert!(has_line(&scene, (200.0, 170.0), (x0, ym)));
}

#[test]
fn the_fourteen_symbols_each_have_a_look_of_their_own() {
    let mut b = Bench::new("gdt2");
    let view = b.plate_view();
    b.ok(
        "drawing.add_datum",
        json!({"view": view, "at": [-30.0, 0.0], "letter": "A"}),
    );
    let symbols = [
        "straightness",
        "flatness",
        "circularity",
        "cylindricity",
        "line_profile",
        "surface_profile",
        "parallelism",
        "perpendicularity",
        "angularity",
        "position",
        "concentricity",
        "symmetry",
        "circular_runout",
        "total_runout",
    ];
    let cell = 2.0 * H;
    let r0 = 0.3 * cell;
    let mut looks: Vec<Vec<String>> = Vec::new();
    for s in symbols {
        let datum = !matches!(
            s,
            "straightness" | "flatness" | "circularity" | "cylindricity"
        );
        let mut args = json!({"view": view, "at": [0.0, 20.0], "symbol": s, "zone": 0.05});
        if datum {
            args["datums"] = json!(["A"]);
        }
        b.ok("drawing.add_gdt_frame", args);
        let scene = b.scene();
        // what is inside the first cell: everything drawn within it, rounded
        let (x0, ym) = (210.0, 178.0);
        let mut inside: Vec<String> = Vec::new();
        for i in &scene.items {
            let pts: Vec<Pt> = match i {
                Item::Line { a, b, .. } => vec![*a, *b],
                Item::Path { points, .. } | Item::Polygon { points, .. } => points.clone(),
                Item::Ellipse { centre, rx, .. } => vec![(centre.0 + rx, centre.1)],
                _ => continue,
            };
            if pts.iter().all(|p| {
                p.0 > x0 + 0.1 && p.0 < x0 + cell - 0.1 && (p.1 - ym).abs() < cell / 2.0 - 0.1
            }) {
                inside.push(format!("{i:?}"));
            }
        }
        assert!(!inside.is_empty(), "{s} draws nothing in its cell");
        // everything stays inside the canvas of 0.3 cells about the middle (arrow heads and
        // all), so the glyph never touches the frame
        for i in &scene.items {
            if let Item::Line { a, b, .. } = i
                && a.0 > x0 + 0.1
                && b.0 < x0 + cell - 0.1
                && (a.1 - ym).abs() < cell / 2.0 - 0.1
            {
                let c = (x0 + cell / 2.0, ym);
                assert!(
                    (a.0 - c.0).abs() <= r0 + 1e-6 && (b.0 - c.0).abs() <= r0 + 1e-6,
                    "{s}"
                );
            }
        }
        looks.push(inside);
        b.ok("session.undo", json!({}));
    }
    for i in 0..looks.len() {
        for j in (i + 1)..looks.len() {
            assert_ne!(
                looks[i], looks[j],
                "{} and {} look alike",
                symbols[i], symbols[j]
            );
        }
    }
    // circles: one for circularity, two for concentricity, one and a cross for position
    let count_circles = |l: &Vec<String>| l.iter().filter(|s| s.starts_with("Ellipse")).count();
    assert_eq!(count_circles(&looks[2]), 1);
    assert_eq!(count_circles(&looks[10]), 2);
    assert_eq!(count_circles(&looks[9]), 1);
    assert_eq!(count_circles(&looks[3]), 1);
}

#[test]
fn the_rules_of_a_frame_are_kept_and_said() {
    let mut b = Bench::new("gdt3");
    let view = b.plate_view();
    let base = |extra: Value| {
        let mut v = json!({"view": view, "at": [0.0, 20.0], "zone": 0.1});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    let e = b.err(
        "drawing.add_gdt_frame",
        base(json!({"symbol": "flatness", "datums": ["A"]})),
    );
    assert!(e.contains("Flatness") && e.contains("no datum"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        base(json!({"symbol": "perpendicularity"})),
    );
    assert!(
        e.contains("Perpendicularity needs at least one datum"),
        "{e}"
    );
    let e = b.err(
        "drawing.add_gdt_frame",
        base(json!({"symbol": "flatness", "diameter": true})),
    );
    assert!(e.contains("Flatness cannot have a diameter zone"), "{e}");
    let e = b.err("drawing.add_gdt_frame", base(json!({"symbol": "wobble"})));
    assert!(e.contains("wobble") && e.contains("flatness"), "{e}");
    let e = b.err("drawing.add_gdt_frame", {
        let mut v = base(json!({"symbol": "position", "datums": ["A", "B", "C", "D"]}));
        v["zone"] = json!(0.1);
        v
    });
    assert!(e.contains("at most three"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        base(json!({"symbol": "position", "datums": ["I"]})),
    );
    assert!(e.contains("capital letter"), "{e}");
    let e = b.err("drawing.add_gdt_frame", {
        let mut v = base(json!({"symbol": "position", "datums": ["A"]}));
        v["zone"] = json!(0);
        v
    });
    assert!(e.contains("above zero"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        base(json!({"symbol": "position", "datums": ["A"], "modifier": "X"})),
    );
    assert!(e.contains("`M`"), "{e}");
    // a datum that is not marked yet is a warning, not an error
    let v = b.run(
        "drawing.add_gdt_frame",
        base(json!({"symbol": "position", "datums": ["A"]})),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(
        v.to_string().contains("Datum feature A is not marked"),
        "{v}"
    );
    assert_eq!(b.notes().len(), 1, "only the good one was added");
}

#[test]
fn a_frame_can_hang_under_a_dimension() {
    let mut b = Bench::new("gdt4");
    let view = b.plate_view();
    let dim = b.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-30.0, -20.0]}, {"at": [30.0, -20.0]}], "offset": [0.0, -10.0]}),
    )["annotation"]
        .as_i64()
        .unwrap();
    let base = json!({"view": view, "symbol": "flatness", "zone": 0.05});
    let mut a = base.clone();
    a["attach"] = json!(dim);
    b.ok("drawing.add_gdt_frame", a);
    let scene = b.scene();
    // the dimension line is 10 below the bottom edge: y = 130 - 10 = 120, middled on x = 200
    let widths = frame_widths("0.05", false, &[]);
    let total: f64 = widths.iter().sum();
    let cell = 2.0 * H;
    let left = 200.0 - total / 2.0;
    let mid = 120.0 - 1.0 - cell / 2.0 - 0.5 * H;
    assert!(has_outline(
        &scene,
        &[
            (left, mid - cell / 2.0),
            (left + total, mid - cell / 2.0),
            (left + total, mid + cell / 2.0),
            (left, mid + cell / 2.0)
        ],
        Some(false)
    ));
    // a frame cannot be attached to a symbol or to what is not there
    let mut bad = base.clone();
    bad["attach"] = json!(9999);
    let e = b.err("drawing.add_gdt_frame", bad);
    assert!(e.contains("9999"), "{e}");
}

// ------------------------------------------------------------------ datums

#[test]
fn a_datum_is_a_box_with_a_letter_on_a_line_from_a_filled_triangle() {
    let mut b = Bench::new("datum");
    let view = b.plate_view();
    b.ok(
        "drawing.add_datum",
        json!({"view": view, "at": [-30.0, 5.0], "letter": "A", "offset": [-12.0, 0.0]}),
    );
    let scene = b.scene();
    // the triangle stands on the left edge at (170, 155), pointing left, one text height long
    let foot = (170.0, 155.0);
    let half = 0.6 * H;
    assert!(has_outline(
        &scene,
        &[
            (foot.0, foot.1 - half),
            (foot.0, foot.1 + half),
            (foot.0 - H, foot.1)
        ],
        Some(true)
    ));
    // the box is two text heights square, 12 away
    let c = (foot.0 - 12.0, foot.1);
    let side = 2.0 * H;
    assert!(has_outline(
        &scene,
        &[
            (c.0 - side / 2.0, c.1 - side / 2.0),
            (c.0 + side / 2.0, c.1 - side / 2.0),
            (c.0 + side / 2.0, c.1 + side / 2.0),
            (c.0 - side / 2.0, c.1 + side / 2.0)
        ],
        Some(false)
    ));
    assert!(has_text(&scene, "A", (c.0, c.1 - 0.5 * H), H));
    // the line joins the triangle's point to the box
    assert!(has_line(
        &scene,
        (foot.0 - H, foot.1),
        (c.0 + side / 2.0, c.1)
    ));
    // a letter is marked once, and I, O and Q are never used
    let e = b.err(
        "drawing.add_datum",
        json!({"view": view, "at": [30.0, 0.0], "letter": "A"}),
    );
    assert!(e.contains("already marked"), "{e}");
    for l in ["I", "O", "Q", "a", "AB", ""] {
        let e = b.err(
            "drawing.add_datum",
            json!({"view": view, "at": [30.0, 0.0], "letter": l}),
        );
        assert!(e.contains("one capital letter"), "{l}: {e}");
    }
}

#[test]
fn a_datum_target_is_a_divided_circle_on_a_leader_to_a_cross() {
    let mut b = Bench::new("target");
    let view = b.plate_view();
    b.ok(
        "drawing.add_datum_target",
        json!({"view": view, "at": [0.0, 20.0], "letter": "A", "number": 2,
               "area": "\u{d8}10", "offset": [0.0, 12.0]}),
    );
    let scene = b.scene();
    let r = 1.3 * H;
    let c = (200.0, 170.0 + 12.0);
    assert!(has_circle(&scene, c, r));
    assert!(has_line(&scene, (c.0 - r, c.1), (c.0 + r, c.1)));
    // the cross on the target point
    let k = 0.6 * H;
    assert!(has_line(
        &scene,
        (200.0 - k, 170.0 - k),
        (200.0 + k, 170.0 + k)
    ));
    assert!(has_text(&scene, "A2", (c.0, c.1 - 0.9 * H), 0.8 * H));
    assert!(has_text(&scene, "\u{d8}10", (c.0, c.1 + 0.25 * H), 0.8 * H));
}

// ------------------------------------------------------------------ changing, undo, save, output

#[test]
fn a_symbol_can_be_changed_and_the_change_is_checked_like_the_first_time() {
    let mut b = Bench::new("set");
    let view = b.plate_view();
    let id = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "ra": 1.6}),
    )["annotation"]
        .as_i64()
        .unwrap();
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"ra": "0.8", "lay": "x"}}),
    );
    let scene = b.scene();
    assert!(
        scene
            .items
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text == "Ra 0.8"))
    );
    assert!(
        !scene
            .items
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text == "Ra 1.6"))
    );
    assert_eq!(b.notes()[0]["caption"], "Machined Ra 0.8 lay x");
    let e = b.err(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"lay": "wavy"}}),
    );
    assert!(e.contains("lay"), "{e}");
    let e = b.err(
        "drawing.set_symbol",
        json!({"annotation": 4242, "settings": {}}),
    );
    assert!(e.contains("4242"), "{e}");
    b.ok("session.undo", json!({}));
    assert_eq!(b.notes()[0]["caption"], "Machined Ra 1.6");
}

#[test]
fn symbols_undo_redo_save_and_come_back_and_go_with_remove_annotation() {
    let mut b = Bench::new("save");
    let view = b.plate_view();
    b.ok(
        "drawing.add_datum",
        json!({"view": view, "at": [-30.0, 0.0], "letter": "A"}),
    );
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "ra": 1.6}),
    );
    b.ok(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [10.0, 20.0],
         "arrow_side": {"kind": "fillet", "size": "a5"}}),
    );
    b.ok(
        "drawing.add_edge_symbol",
        json!({"view": view, "at": [20.0, 20.0], "size": 0.3}),
    );
    b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [-10.0, 20.0],
         "symbol": "flatness", "zone": 0.05}),
    );
    b.ok(
        "drawing.add_datum_target",
        json!({"view": view, "at": [30.0, 0.0], "letter": "A"}),
    );
    assert_eq!(b.notes().len(), 6);
    let before = b.scene();
    // one step each
    b.ok("session.undo", json!({}));
    assert_eq!(b.notes().len(), 5);
    b.ok("session.redo", json!({}));
    assert_eq!(b.notes().len(), 6);
    assert_eq!(b.scene(), before);
    // saved and opened again
    let doc = b.s.active().unwrap().to_owned();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "marked-drawing", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    let kinds_before: Vec<Value> = b.notes().iter().map(|n| n["kind"].clone()).collect();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    let kinds_after: Vec<Value> = b.notes().iter().map(|n| n["kind"].clone()).collect();
    assert_eq!(kinds_after, kinds_before);
    assert_eq!(b.scene(), before, "drawn the same after reopening");
    // taken off with the command that takes the others off
    let id = b.notes()[1]["id"].as_i64().unwrap();
    b.ok("drawing.remove_annotation", json!({"id": id}));
    assert_eq!(b.notes().len(), 5);
}

#[test]
fn the_svg_carries_the_symbols_as_lines_circles_and_words() {
    let mut b = Bench::new("svg");
    let view = b.plate_view();
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "kind": "machining_prohibited", "ra": 1.6}),
    );
    b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [20.0, 20.0], "symbol": "flatness", "zone": 0.05}),
    );
    let svg = b.svg("marks.svg");
    let height = b.scene().height;
    let n = |v: f64| {
        let s = format!("{v:.4}");
        let s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
        if s.is_empty() || s == "-0" {
            "0".to_owned()
        } else {
            s
        }
    };
    // the apex-to-leg line of the surface symbol: (200, 170) to (200 + run, 170 + 10.5)
    let run = leg_run(3.0 * H);
    let line = format!(
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
        n(200.0),
        n(height - 170.0),
        n(200.0 + run),
        n(height - (170.0 + 3.0 * H))
    );
    assert!(svg.contains(&line), "{line}");
    assert!(svg.contains(">Ra 1.6</text>"));
    assert!(svg.contains(">0.05</text>"));
    // the inscribed circle
    let circle = format!(
        "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
        n(200.0),
        n(height - (170.0 + 3.0 * H - H)),
        n(H),
        n(H)
    );
    assert!(svg.contains(&circle), "{circle}");
}

#[test]
fn the_dxf_and_the_pdf_and_the_picture_carry_the_symbols_too() {
    let mut b = Bench::new("outputs");
    let view = b.plate_view();
    let plain = b.ok(
        "drawing.export_dxf",
        json!({"path": "plain.dxf", "overwrite": true}),
    );
    let _ = plain;
    let plain_dxf = std::fs::read_to_string(b.dir.join("plain.dxf")).unwrap();
    b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.0], "symbol": "circularity", "zone": 0.02}),
    );
    b.ok(
        "drawing.export_dxf",
        json!({"path": "marked.dxf", "overwrite": true}),
    );
    let dxf = std::fs::read_to_string(b.dir.join("marked.dxf")).unwrap();
    // the frame's words and a circle for the symbol, on the layer of annotations
    assert!(dxf.contains("0.02"), "the zone is in the DXF");
    assert!(dxf.matches("CIRCLE").count() > plain_dxf.matches("CIRCLE").count());
    b.ok(
        "drawing.export_pdf",
        json!({"path": "marked.pdf", "overwrite": true}),
    );
    assert!(std::fs::metadata(b.dir.join("marked.pdf")).unwrap().len() > 500);
    b.ok(
        "drawing.export_png",
        json!({"path": "marked.png", "overwrite": true}),
    );
    assert!(std::fs::metadata(b.dir.join("marked.png")).unwrap().len() > 500);
}

// ------------------------------------------------------------------ keeping clear of the numbers

type Box2 = (f64, f64, f64, f64);

/// The box a text covers: from its start to its end by the width of its words, from the baseline
/// up by the height of a capital.
fn text_box(text: &str, at: Pt, height: f64, align: &str, bold: bool) -> Box2 {
    let w = text_width(text, height, bold);
    let x0 = match align {
        "centre" | "center" => at.0 - w / 2.0,
        "right" => at.0 - w,
        _ => at.0,
    };
    (x0, at.1, x0 + w, at.1 + height)
}

fn join(a: Option<Box2>, b: Box2) -> Option<Box2> {
    Some(match a {
        None => b,
        Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
    })
}

/// The box round a drawn thing, whatever it is.
fn item_box(i: &Item) -> Option<Box2> {
    let of = |pts: &[Pt]| pts.iter().fold(None, |a, p| join(a, (p.0, p.1, p.0, p.1)));
    match i {
        Item::Line { a, b, .. } => of(&[*a, *b]),
        Item::Path { points, .. } | Item::Polygon { points, .. } => of(points),
        Item::Ellipse { centre, rx, ry, .. } => {
            Some((centre.0 - rx, centre.1 - ry, centre.0 + rx, centre.1 + ry))
        }
        Item::Text {
            text,
            at,
            height,
            align,
            bold,
            ..
        } => Some(text_box(text, *at, *height, align, *bold)),
        _ => None,
    }
}

fn overlap(a: Box2, b: Box2) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// The box round everything the scene has that the other scene has not.
fn added_box(before: &Scene, after: &Scene) -> Option<Box2> {
    let old: Vec<String> = before
        .items
        .iter()
        .map(|i| i.to_json().to_string())
        .collect();
    after
        .items
        .iter()
        .filter(|i| !old.contains(&i.to_json().to_string()))
        .filter_map(item_box)
        .fold(None, join)
}

/// The box of the text with these words in the scene.
fn words_box(scene: &Scene, words: &str) -> Box2 {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text {
                text,
                at,
                height,
                align,
                bold,
                ..
            } if text == words => Some(text_box(text, *at, *height, align, *bold)),
            _ => None,
        })
        .next()
        .unwrap_or_else(|| panic!("no text {words}"))
}

#[test]
fn a_surface_symbol_dropped_next_to_a_dimension_stands_clear_of_its_number() {
    // a dimension of the plate's width above the top edge: its number is 10 mm above the edge,
    // straight above the middle, where a symbol put on the middle of that edge would stand
    for (edge_at, dim_points, offset, flip, name) in [
        (
            [0.0, 20.0],
            [[-30.0, 20.0], [30.0, 20.0]],
            [0.0, 10.0],
            false,
            "above the top edge",
        ),
        // (the symbol of the bottom edge stands on the other side of it, under the plate)
        (
            [0.0, -20.0],
            [[-30.0, -20.0], [30.0, -20.0]],
            [0.0, -10.0],
            true,
            "under the bottom edge",
        ),
    ] {
        let mut b = Bench::new(&format!("clear-{}", name.replace(' ', "-")));
        let view = b.plate_view();
        b.ok(
            "drawing.add_dimension",
            json!({"view": view, "kind": "linear",
                   "points": [{"at": dim_points[0]}, {"at": dim_points[1]}], "offset": offset}),
        );
        let before = b.scene();
        let number = words_box(&before, "60");
        let r = b.ok(
            "drawing.add_surface_texture",
            json!({"view": view, "at": edge_at, "kind": "machining_required", "ra": 1.6,
                   "flip": flip}),
        );
        let after = b.scene();
        let symbol = added_box(&before, &after).expect("the symbol is drawn");
        assert!(
            !overlap(symbol, number),
            "{name}: the symbol {symbol:?} covers the number {number:?}: {r}"
        );
        // it was slid along the edge, by whole half text heights (the step it looks in), and
        // is still on the edge (the same y)
        let slid = r["at"][0].as_f64().unwrap();
        let steps = slid / (0.5 * H);
        assert!(
            slid.abs() > 1e-6 && near(steps, steps.round()),
            "{name}: slid {slid}"
        );
        let y = if edge_at[1] > 0.0 { 170.0 } else { 130.0 };
        assert!(
            near(r["at"][1].as_f64().unwrap(), edge_at[1])
                && r["edge"]["distance"].as_f64().unwrap() < 1.0,
            "{name}: on the edge at y {y}: {r}"
        );
    }
}

// ------------------------------------------------------------------ wave 2C: several surfaces

/// A path whose points are these (first, a middle one by index, last), and how many it has.
fn path_with(scene: &Scene, n: usize, at: &[(usize, Pt)]) -> bool {
    scene.items.iter().any(|i| match i {
        Item::Path { points, .. } if points.len() == n => {
            at.iter().all(|(k, p)| same(points[*k], *p))
        }
        _ => false,
    })
}

fn paths_of(scene: &Scene, n: usize) -> Vec<Vec<Pt>> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path { points, .. } if points.len() == n => Some(points.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn several_roughness_symbols_stand_on_one_drawing_each_with_its_own_value() {
    let mut b = Bench::new("surf-many");
    let view = b.plate_view();
    for (at, ra) in [
        ([0.0, 20.0], "1.6"),
        ([0.0, -20.0], "0.8"),
        ([-30.0, 0.0], "6.3"),
    ] {
        b.ok(
            "drawing.add_surface_texture",
            json!({"view": view, "at": at, "ra": ra}),
        );
    }
    let l = b.ok("drawing.list_surface_textures", json!({}));
    assert_eq!(l["count"], 3, "{l}");
    let ras: Vec<&str> = l["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["ra"].as_str().unwrap())
        .collect();
    assert_eq!(ras, ["1.6", "0.8", "6.3"]);
    assert!(l["all_other_surfaces"].is_null(), "{l}");
    // each one is drawn: three words on the sheet
    let svg = b.svg("many.svg");
    for t in ["Ra 1.6", "Ra 0.8", "Ra 6.3"] {
        assert_eq!(svg.matches(&format!(">{t}</text>")).count(), 1, "{t}");
    }
}

#[test]
fn the_all_other_surfaces_form_is_the_symbol_then_a_basic_symbol_in_brackets() {
    let mut b = Bench::new("surf-others");
    let view = b.plate_view();
    // free on the sheet: (0, -30) from the view's middle is the sheet's (200, 120), no edge near
    let r = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, -30.0], "ra": "3.2", "others": true}),
    );
    assert_eq!(r["symbol"]["caption"], "All other surfaces Ra 3.2", "{r}");
    assert!(r["edge"].is_null(), "{r}");
    let scene = b.scene();
    let long = 3.0 * H;
    let run = leg_run(long);
    let bar = (tw("Ra 3.2") + H).max(2.5 * H);
    // the ordinary symbol first: apex at (200, 120), the line on its long leg
    let top_long = (200.0 + run, 120.0 + long);
    assert!(has_line(&scene, (200.0, 120.0), top_long));
    assert!(has_line(&scene, top_long, (top_long.0 + bar, top_long.1)));
    // then, a text height further on, the left bracket, the basic symbol (short leg 1.5 high, long
    // leg 3 high) and the right bracket, each 0.6 of a text height from the basic symbol
    let left = top_long.0 + bar + H;
    let short_run = leg_run(1.5 * H);
    let apex = left + 0.6 * H + short_run;
    assert!(has_line(
        &scene,
        (apex, 120.0),
        (apex - short_run, 120.0 + 1.5 * H)
    ));
    assert!(has_line(&scene, (apex, 120.0), (apex + run, 120.0 + long)));
    let right = apex + run + 0.6 * H;
    let (bottom, top) = (120.0 - 0.2 * H, 120.0 + long + 0.2 * H);
    let middle = 0.5 * (bottom + top);
    assert!(path_with(
        &scene,
        3,
        &[
            (0, (left + 0.3 * H, top)),
            (1, (left, middle)),
            (2, (left + 0.3 * H, bottom))
        ]
    ));
    assert!(path_with(
        &scene,
        3,
        &[
            (0, (right - 0.3 * H, top)),
            (1, (right, middle)),
            (2, (right - 0.3 * H, bottom))
        ]
    ));
    // the SVG has both brackets as polylines and the words once
    let svg = b.svg("others.svg");
    assert!(svg.matches("<polyline").count() >= 2);
    assert_eq!(svg.matches(">Ra 3.2</text>").count(), 1);
    // the list keeps it apart from the marked surfaces
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "ra": "1.6"}),
    );
    let l = b.ok("drawing.list_surface_textures", json!({}));
    assert_eq!(l["count"], 2, "{l}");
    assert_eq!(l["surfaces"].as_array().unwrap().len(), 1);
    assert_eq!(l["all_other_surfaces"]["ra"], "3.2");
}

#[test]
fn there_is_one_all_other_surfaces_symbol_and_it_is_not_the_all_round_one() {
    let mut b = Bench::new("surf-others2");
    let view = b.plate_view();
    let first = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, -30.0], "ra": "3.2", "others": true}),
    )["annotation"]
        .as_i64()
        .unwrap();
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [20.0, -30.0], "ra": "6.3", "others": true}),
    );
    assert!(e.contains("already has an"), "{e}");
    let e = b.err(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [20.0, -30.0], "ra": "6.3", "others": true, "all_around": true}),
    );
    assert!(e.contains("all-round"), "{e}");
    // an ordinary one cannot be turned into a second "others"
    let other = b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "ra": "1.6"}),
    )["annotation"]
        .as_i64()
        .unwrap();
    let e = b.err(
        "drawing.set_symbol",
        json!({"annotation": other, "settings": {"others": true}}),
    );
    assert!(e.contains("already this sheet"), "{e}");
    // the first one can still be changed
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": first, "settings": {"ra": "12.5"}}),
    );
    let l = b.ok("drawing.list_surface_textures", json!({}));
    assert_eq!(l["all_other_surfaces"]["ra"], "12.5");
    // and the file keeps it
    b.ok(
        "document.save",
        json!({"path": "rest.sforge", "overwrite": true}),
    );
}

// ------------------------------------------------------------------ wave 2C: weld finish

/// The x of the weld glyph on the arrow side of a fillet with the size `a5`, for a reference line
/// that starts at `start`, running right.
fn glyph_x(start: f64) -> f64 {
    start + 2.0 * H + tw("a5") + 0.5 * H
}

fn weld(b: &mut Bench, view: i64, side: Value, offset: [f64; 2]) -> Value {
    b.ok(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.2], "offset": offset, "arrow_side": side}),
    )
}

#[test]
fn a_flat_finish_is_a_straight_line_outside_the_weld_with_the_letter_beyond_it() {
    let mut b = Bench::new("weld-flat");
    let view = b.plate_view();
    let r = weld(
        &mut b,
        view,
        json!({"kind": "fillet", "size": "a5", "contour": "flat", "finish": "g"}),
        [14.0, 10.0],
    );
    assert!(
        r["symbol"]["caption"]
            .as_str()
            .unwrap()
            .contains("flat finish (G)"),
        "{r}"
    );
    let scene = b.scene();
    // the line starts at (214, 180) and the weld hangs below it: the contour is 1.3 text heights
    // under the reference line, as wide as the weld symbol
    let xs = glyph_x(214.0);
    let y = 180.0 - 1.3 * H;
    assert!(has_line(&scene, (xs, y), (xs + H, y)));
    // the letter stands a fifth of a text height below the line, its capitals hanging from there
    assert!(has_text(&scene, "G", (xs + 0.5 * H, y - 0.2 * H - H), H));
}

#[test]
fn a_convex_contour_bulges_away_from_the_weld_and_a_concave_one_into_it() {
    let mut b = Bench::new("weld-arc");
    let view = b.plate_view();
    weld(
        &mut b,
        view,
        json!({"kind": "fillet", "size": "a5", "contour": "convex", "finish": "M"}),
        [14.0, 10.0],
    );
    let scene = b.scene();
    let xs = glyph_x(214.0);
    let y = 180.0 - 1.3 * H;
    let sag = 0.25 * H;
    // an arc of 13 points from end to end, the middle one a quarter text height outside the chord
    let arcs = paths_of(&scene, 13);
    assert_eq!(arcs.len(), 1, "one arc");
    let arc = &arcs[0];
    assert!(same(arc[0], (xs, y)) && same(arc[12], (xs + H, y)));
    assert!(same(arc[6], (xs + 0.5 * H, y - sag)), "{:?}", arc[6]);
    // every point is on one circle through the ends and the middle: radius (c^2 + s^2) / 2s with
    // c half the chord
    let radius = ((0.5 * H) * (0.5 * H) + sag * sag) / (2.0 * sag);
    let centre = (xs + 0.5 * H, y - sag + radius);
    for p in arc {
        assert!(
            near((p.0 - centre.0).hypot(p.1 - centre.1), radius),
            "{p:?}"
        );
    }
    // the letter is outside the bulge
    assert!(has_text(
        &scene,
        "M",
        (xs + 0.5 * H, y - sag - 0.2 * H - H),
        H
    ));

    // concave on the other side of the line: hollow, towards the reference line
    let mut c = Bench::new("weld-arc2");
    let view = c.plate_view();
    c.ok(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.2], "offset": [14.0, 10.0],
               "other_side": {"kind": "fillet", "size": "a5", "contour": "concave",
                              "finish": "R"}}),
    );
    let scene = c.scene();
    // above the line the weld stands up from 180 and the contour is 1.3 text heights above it;
    // concave means the middle is nearer the line, a quarter text height below the chord
    let y = 180.0 + 1.3 * H;
    let arcs = paths_of(&scene, 13);
    assert_eq!(arcs.len(), 1);
    assert!(
        same(arcs[0][6], (xs + 0.5 * H, y - sag)),
        "{:?}",
        arcs[0][6]
    );
    assert!(same(arcs[0][0], (xs, y)) && same(arcs[0][12], (xs + H, y)));
    // the letter stands above the contour symbol (a hollow one reaches no further than its ends)
    assert!(has_text(&scene, "R", (xs + 0.5 * H, y + 0.2 * H), H));
}

#[test]
fn a_projected_height_with_no_circled_p_is_not_written() {
    // a frame read from a file that has a height but no P: the height is left out of the cell
    // and out of its width
    use sf_drawing::symbols::GdtFrame;
    let with = |modifier: &str| {
        GdtFrame::from_json(
            &json!({"symbol": "position", "zone": "0.1", "diameter": true,
            "modifier": modifier, "projected": "12", "datums": [{"letters": "A", "modifier": ""}]}),
        )
    };
    let (no_p, with_p) = (with("M"), with("MP"));
    let room = 0.3 * H + 1.4 * H;
    let tol = |f: &GdtFrame| f.cell_widths(H)[1];
    assert!(near(tol(&no_p), tw("\u{d8}0.1") + H + room));
    assert!(near(
        tol(&with_p),
        tw("\u{d8}0.1") + H + 2.0 * room + tw("12")
    ));
    let texts = |f: &GdtFrame| {
        f.prims(H)
            .iter()
            .filter(|p| matches!(p, sf_drawing::symbols::Prim::Text { text, .. } if text == "12"))
            .count()
    };
    assert_eq!((texts(&no_p), texts(&with_p)), (0, 1));
}

#[test]
fn a_finish_letter_alone_stands_outside_the_weld_and_a_leftward_line_keeps_it_on_the_weld() {
    let mut b = Bench::new("weld-letter");
    let view = b.plate_view();
    weld(
        &mut b,
        view,
        json!({"kind": "fillet", "size": "a5", "finish": "C"}),
        [-14.0, 10.0],
    );
    let scene = b.scene();
    // the line runs left from (186, 180): the weld symbol is a text height wide, put after the
    // size words, all counted back from the start
    let x = 2.0 * H + tw("a5") + 0.5 * H;
    let gx = 186.0 - (x + H);
    assert!(has_text(
        &scene,
        "C",
        (gx + 0.5 * H, 180.0 - 1.3 * H - 0.2 * H - H),
        H
    ));
    // no contour symbol: no arc, no line under the weld
    assert!(paths_of(&scene, 13).is_empty());
    assert!(!has_line(
        &scene,
        (gx, 180.0 - 1.3 * H),
        (gx + H, 180.0 - 1.3 * H)
    ));
}

#[test]
fn a_finish_is_checked_and_can_be_changed_afterwards() {
    let mut b = Bench::new("weld-set");
    let view = b.plate_view();
    let e = b.err(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.2],
               "arrow_side": {"kind": "fillet", "contour": "wavy"}}),
    );
    assert!(e.contains("is none of them") && e.contains("flat"), "{e}");
    let e = b.err(
        "drawing.add_weld_symbol",
        json!({"view": view, "at": [0.0, 20.2],
               "arrow_side": {"kind": "fillet", "finish": "Z"}}),
    );
    assert!(e.contains("C, G, H, M, P, R, U"), "{e}");
    let id = weld(
        &mut b,
        view,
        json!({"kind": "fillet", "size": "a5"}),
        [14.0, 10.0],
    )["annotation"]
        .as_i64()
        .unwrap();
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"arrow_side":
            {"kind": "fillet", "size": "a5", "contour": "flat", "finish": "G"}}}),
    );
    let scene = b.scene();
    let xs = glyph_x(214.0);
    assert!(has_line(
        &scene,
        (xs, 180.0 - 1.3 * H),
        (xs + H, 180.0 - 1.3 * H)
    ));
    let e = b.err(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"arrow_side":
            {"kind": "fillet", "contour": "flat", "finish": "Q"}}}),
    );
    assert!(e.contains("finishing method"), "{e}");
    // a symbol without a finish is the file it was: no new members in it
    let plain = weld(&mut b, view, json!({"kind": "fillet"}), [14.0, 10.0]);
    let notes = b.notes();
    let n = notes
        .iter()
        .find(|n| n["id"] == plain["annotation"])
        .unwrap();
    assert!(!n.to_string().contains("contour"), "{n}");
}

// ------------------------------------------------------------------ wave 2C: frame modifiers

#[test]
fn a_frame_writes_each_modifier_as_a_circled_letter_and_the_projected_height_after_p() {
    let mut b = Bench::new("gdt-mod");
    let view = b.plate_view();
    // typed in the wrong order: written M then P
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "position", "zone": 0.1,
               "diameter": true, "modifier": "p m", "projected": 12, "datums": ["A", "B(M)"]}),
    );
    assert_eq!(
        r["symbol"]["caption"], "Position \u{d8}0.1 (M) (P) 12 A B(M)",
        "{r}"
    );
    let scene = b.scene();
    let room = 0.3 * H + 1.4 * H;
    let cell = 2.0 * H;
    let zone = tw("\u{d8}0.1");
    let tol = zone + H + 2.0 * room + tw("12");
    let widths = [
        cell,
        tol,
        (tw("A") + H).max(cell),
        (tw("B") + H + room).max(cell),
    ];
    let total: f64 = widths.iter().sum();
    let (x0, ym) = (210.0, 178.0);
    assert!(has_outline(
        &scene,
        &[
            (x0, ym - cell / 2.0),
            (x0 + total, ym - cell / 2.0),
            (x0 + total, ym + cell / 2.0),
            (x0, ym + cell / 2.0)
        ],
        Some(false)
    ));
    // two circles, 1.7 text heights apart, the M first, each with its letter
    let first = x0 + cell + 0.5 * H + zone + 0.3 * H + 0.7 * H;
    let second = first + room;
    assert!(has_circle(&scene, (first, ym), 0.7 * H));
    assert!(has_circle(&scene, (second, ym), 0.7 * H));
    assert!(has_text(&scene, "M", (first, ym - 0.32 * H), 0.8 * H));
    assert!(has_text(&scene, "P", (second, ym - 0.32 * H), 0.8 * H));
    // the height of the projected zone follows the second circle, on the baseline of the words
    let after = x0 + cell + 0.5 * H + zone + 0.3 * H + 2.0 * room;
    assert!(has_text(&scene, "12", (after, ym - 0.5 * H), H));
    // the datum B has its own M after it: the frame is as wide as its cells
    assert!(has_line(
        &scene,
        (x0 + cell + tol, ym - cell / 2.0),
        (x0 + cell + tol, ym + cell / 2.0)
    ));
    // the SVG has the letters and the height
    let svg = b.svg("gdt-mod.svg");
    assert!(svg.contains(">P</text>") && svg.contains(">12</text>"));
}

#[test]
fn free_state_and_tangent_plane_are_circled_letters_too() {
    let mut b = Bench::new("gdt-ft");
    let view = b.plate_view();
    b.ok(
        "drawing.add_datum",
        json!({"view": view, "at": [-30.0, 0.0], "letter": "A"}),
    );
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "flatness", "zone": 0.05,
               "modifier": "F T"}),
    );
    assert_eq!(r["symbol"]["caption"], "Flatness 0.05 (F) (T)", "{r}");
    let scene = b.scene();
    let room = 0.3 * H + 1.4 * H;
    let c1 = 210.0 + 2.0 * H + 0.5 * H + tw("0.05") + 0.3 * H + 0.7 * H;
    assert!(has_circle(&scene, (c1, 178.0), 0.7 * H));
    assert!(has_circle(&scene, (c1 + room, 178.0), 0.7 * H));
    assert!(has_text(&scene, "F", (c1, 178.0 - 0.32 * H), 0.8 * H));
    assert!(has_text(
        &scene,
        "T",
        (c1 + room, 178.0 - 0.32 * H),
        0.8 * H
    ));
    // without a P there is no height written
    let e = b.err(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "flatness", "zone": 0.05,
               "modifier": "T", "projected": 5}),
    );
    assert!(e.contains("needs the modifier `P`"), "{e}");
}

#[test]
fn the_modifier_rules_are_kept_and_said() {
    let mut b = Bench::new("gdt-rules");
    let view = b.plate_view();
    let frame = |symbol: &str, modifier: &str| {
        let mut v = json!({"view": view, "at": [0.0, 20.2], "symbol": symbol, "zone": 0.1,
                           "modifier": modifier});
        if !matches!(symbol, "flatness" | "straightness") {
            v["datums"] = json!(["A"]);
        }
        v
    };
    let e = b.err("drawing.add_gdt_frame", frame("position", "ML"));
    assert!(e.contains("cannot both"), "{e}");
    let e = b.err("drawing.add_gdt_frame", frame("flatness", "P"));
    assert!(e.contains("no projected tolerance zone"), "{e}");
    let e = b.err("drawing.add_gdt_frame", frame("position", "T"));
    assert!(e.contains("no tangent plane"), "{e}");
    let e = b.err("drawing.add_gdt_frame", frame("position", "MM"));
    assert!(e.contains("twice"), "{e}");
    let e = b.err("drawing.add_gdt_frame", frame("position", "S"));
    assert!(e.contains("`S` is none of them"), "{e}");
    // the one that is allowed, and the change with set_symbol is checked the same way
    let id = b.ok("drawing.add_gdt_frame", frame("perpendicularity", "P"))["annotation"]
        .as_i64()
        .unwrap();
    let e = b.err(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"modifier": "PM", "projected": "x"}}),
    );
    assert!(e.contains("above zero"), "{e}");
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"modifier": "pL", "projected": 8}}),
    );
    assert_eq!(
        b.notes().last().unwrap()["caption"],
        "Perpendicularity 0.1 (L) (P) 8 A"
    );
}

// ------------------------------------------------------------------ wave 3C: zone forms, datum modifiers, composite frames

const ROOM: f64 = 0.3 * H + 1.4 * H;

#[test]
fn a_zone_form_is_written_after_the_figure_and_widens_the_cell() {
    let mut b = Bench::new("gdt-form");
    let view = b.plate_view();
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "position", "zone": 0.1,
               "diameter": true, "zone_form": "cz", "datums": ["A"]}),
    );
    assert_eq!(r["symbol"]["caption"], "Position \u{d8}0.1 A CZ", "{r}");
    let scene = b.scene();
    let cell = 2.0 * H;
    let (x0, ym) = (210.0, 178.0);
    let zone = tw("\u{d8}0.1");
    // the cell: the figure with half a text height either side, then half a height and the word
    let tol = zone + H + 0.5 * H + tw("CZ");
    let a = (tw("A") + H).max(cell);
    let total = cell + tol + a;
    assert!(has_outline(
        &scene,
        &[
            (x0, ym - cell / 2.0),
            (x0 + total, ym - cell / 2.0),
            (x0 + total, ym + cell / 2.0),
            (x0, ym + cell / 2.0)
        ],
        Some(false)
    ));
    // the word stands 0.3 H past the figure and half a height more, on the baseline
    let at = x0 + cell + 0.5 * H + zone + 0.3 * H + 0.5 * H;
    assert!(has_text(&scene, "CZ", (at, ym - 0.5 * H), H));
    // the datum cell starts where the tolerance cell ends
    assert!(has_line(
        &scene,
        (x0 + cell + tol, ym - cell / 2.0),
        (x0 + cell + tol, ym + cell / 2.0)
    ));
}

#[test]
fn an_unequally_disposed_zone_writes_its_signed_offset_and_statistical_goes_anywhere() {
    let mut b = Bench::new("gdt-uz");
    let view = b.plate_view();
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "surface_profile", "zone": 0.2,
               "zone_form": "UZ", "uz": 0.05, "datums": ["A"]}),
    );
    assert_eq!(
        r["symbol"]["caption"], "Profile of a surface 0.2 A UZ +0.05",
        "{r}"
    );
    let scene = b.scene();
    let at = 210.0 + 2.0 * H + 0.5 * H + tw("0.2") + 0.3 * H + 0.5 * H;
    assert!(has_text(&scene, "UZ +0.05", (at, 178.0 - 0.5 * H), H));
    // a minus sign is kept as typed
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "line_profile", "zone": 0.2,
               "zone_form": "UZ", "uz": "-0.1"}),
    );
    assert_eq!(
        r["symbol"]["caption"], "Profile of a line 0.2 UZ -0.1",
        "{r}"
    );
    // ST on a form tolerance
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "flatness", "zone": 0.05,
               "zone_form": "ST"}),
    );
    assert_eq!(r["symbol"]["caption"], "Flatness 0.05 ST", "{r}");
}

#[test]
fn the_zone_form_rules_are_kept_and_said() {
    let mut b = Bench::new("gdt-form-rules");
    let view = b.plate_view();
    let frame = |symbol: &str, extra: Value| {
        let mut v = json!({"view": view, "at": [0.0, 20.2], "symbol": symbol, "zone": 0.1});
        if !matches!(
            symbol,
            "flatness" | "circularity" | "line_profile" | "surface_profile"
        ) {
            v["datums"] = json!(["A"]);
        }
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("position", json!({"zone_form": "UZ", "uz": 0.1})),
    );
    assert!(e.contains("profile tolerances"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("surface_profile", json!({"zone_form": "UZ"})),
    );
    assert!(e.contains("needs an offset"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("surface_profile", json!({"zone_form": "UZ", "uz": 0})),
    );
    assert!(e.contains("needs an offset"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("surface_profile", json!({"zone_form": "CZ", "uz": 0.1})),
    );
    assert!(e.contains("belongs to the zone form `UZ`"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("circularity", json!({"zone_form": "CZ"})),
    );
    assert!(e.contains("no combined zone"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("position", json!({"zone_form": "XX"})),
    );
    assert!(e.contains("is none of them"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("position", json!({"uz": 0.1})),
    );
    assert!(e.contains("needs the zone form `UZ`"), "{e}");
    // changed afterwards the same rules hold, and the form can be taken off
    let id = b.ok(
        "drawing.add_gdt_frame",
        frame("position", json!({"zone_form": "CZ"})),
    )["annotation"]
        .as_i64()
        .unwrap();
    let e = b.err(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"zone_form": "UZ", "uz": "0.1"}}),
    );
    assert!(e.contains("profile tolerances"), "{e}");
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"zone_form": ""}}),
    );
    assert_eq!(b.notes().last().unwrap()["caption"], "Position 0.1 A");
}

#[test]
fn a_datum_cell_carries_the_circled_letters_too() {
    let mut b = Bench::new("gdt-datum-mod");
    let view = b.plate_view();
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "position", "zone": 0.1,
               "datums": ["A", {"letters": "B", "modifier": "fm"}, "C(P)"]}),
    );
    // typed F then M: written M then F
    assert_eq!(r["symbol"]["caption"], "Position 0.1 A B(MF) C(P)", "{r}");
    let scene = b.scene();
    let cell = 2.0 * H;
    let (x0, ym) = (210.0, 178.0);
    let tol = (tw("0.1") + H).max(cell);
    let wa = (tw("A") + H).max(cell);
    let wb = (tw("B") + H + 2.0 * ROOM).max(cell);
    let bx = x0 + cell + tol + wa;
    // B's two circles: 0.3 H past the letter and 0.7 H to the middle, 1.7 H apart
    let c1 = bx + 0.5 * H + tw("B") + 0.3 * H + 0.7 * H;
    assert!(has_circle(&scene, (c1, ym), 0.7 * H));
    assert!(has_circle(&scene, (c1 + ROOM, ym), 0.7 * H));
    assert!(has_text(&scene, "M", (c1, ym - 0.32 * H), 0.8 * H));
    assert!(has_text(&scene, "F", (c1 + ROOM, ym - 0.32 * H), 0.8 * H));
    // C's cell starts after the two-circle cell of B
    let cx = bx + wb;
    assert!(has_line(
        &scene,
        (cx, ym - cell / 2.0),
        (cx, ym + cell / 2.0)
    ));
    let c2 = cx + 0.5 * H + tw("C") + 0.3 * H + 0.7 * H;
    assert!(has_circle(&scene, (c2, ym), 0.7 * H));
    assert!(has_text(&scene, "P", (c2, ym - 0.32 * H), 0.8 * H));
    // the rules: M and L not together, T means nothing on a datum, none twice
    for (m, why) in [
        ("ML", "cannot both"),
        ("T", "is none of them"),
        ("MM", "twice"),
    ] {
        let e = b.err(
            "drawing.add_gdt_frame",
            json!({"view": view, "at": [0.0, 20.2], "symbol": "position", "zone": 0.1,
                   "datums": [{"letters": "A", "modifier": m}]}),
        );
        assert!(e.contains(why), "{m}: {e}");
    }
}

#[test]
fn a_composite_frame_stacks_a_finer_row_under_a_shared_symbol_cell() {
    let mut b = Bench::new("gdt-composite");
    let view = b.plate_view();
    let r = b.ok(
        "drawing.add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.2], "symbol": "position", "zone": 0.5,
               "diameter": true, "datums": ["A", "B"],
               "lower": {"zone": 0.1, "datums": ["A"], "modifier": "M"}}),
    );
    assert_eq!(
        r["symbol"]["caption"], "Position \u{d8}0.5 A B | 0.1 (M) A",
        "{r}"
    );
    let scene = b.scene();
    let s = 2.0 * H;
    let (x0, ym) = (210.0, 178.0);
    let up = [
        (tw("\u{d8}0.5") + H).max(s),
        (tw("A") + H).max(s),
        (tw("B") + H).max(s),
    ];
    let low = [(tw("0.1") + H + ROOM).max(s), (tw("A") + H).max(s)];
    let (up_total, low_total) = (s + up.iter().sum::<f64>(), s + low.iter().sum::<f64>());
    // one box for the symbol over both rows, then a box for each row
    assert!(has_outline(
        &scene,
        &[
            (x0, ym - 1.5 * s),
            (x0 + s, ym - 1.5 * s),
            (x0 + s, ym + s / 2.0),
            (x0, ym + s / 2.0)
        ],
        Some(false)
    ));
    assert!(has_outline(
        &scene,
        &[
            (x0 + s, ym - s / 2.0),
            (x0 + up_total, ym - s / 2.0),
            (x0 + up_total, ym + s / 2.0),
            (x0 + s, ym + s / 2.0)
        ],
        Some(false)
    ));
    assert!(has_outline(
        &scene,
        &[
            (x0 + s, ym - 1.5 * s),
            (x0 + low_total, ym - 1.5 * s),
            (x0 + low_total, ym - s / 2.0),
            (x0 + s, ym - s / 2.0)
        ],
        Some(false)
    ));
    // the symbol stands in the middle of its tall box, on the line between the rows
    assert!(has_circle(
        &scene,
        (x0 + s / 2.0, ym - s / 2.0),
        0.65 * 0.3 * s
    ));
    // the lower row's words one cell lower, and its own circle for the M
    let lx = x0 + s + 0.5 * H;
    assert!(has_text(&scene, "0.1", (lx, ym - s - 0.5 * H), H));
    let c = lx + tw("0.1") + 0.3 * H + 0.7 * H;
    assert!(has_circle(&scene, (c, ym - s), 0.7 * H));
    assert!(has_text(
        &scene,
        "A",
        (x0 + s + low[0] + 0.5 * H, ym - s - 0.5 * H),
        H
    ));
    // the lower row's divider between its tolerance and datum cells
    assert!(has_line(
        &scene,
        (x0 + s + low[0], ym - 1.5 * s),
        (x0 + s + low[0], ym - s / 2.0)
    ));
    // the upper row is where a plain frame's is
    assert!(has_text(
        &scene,
        "\u{d8}0.5",
        (x0 + s + 0.5 * H, ym - 0.5 * H),
        H
    ));
}

#[test]
fn the_rules_of_a_composite_frame_are_kept_and_said() {
    let mut b = Bench::new("gdt-composite-rules");
    let view = b.plate_view();
    let frame = |symbol: &str, lower: Value| {
        let mut v = json!({"view": view, "at": [0.0, 20.2], "symbol": symbol, "zone": 0.5,
                           "lower": lower});
        if symbol == "position" {
            v["datums"] = json!(["A"]);
        }
        v
    };
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("flatness", json!({"zone": 0.1})),
    );
    assert!(e.contains("cannot be a composite frame"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("position", json!({"zone": 0.5})),
    );
    assert!(e.contains("finer zone"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("position", json!({"zone": 0.7})),
    );
    assert!(e.contains("finer zone"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("position", json!({"zone": "x"})),
    );
    assert!(e.contains("above zero"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame("line_profile", json!({"zone": 0.1, "diameter": true})),
    );
    assert!(e.contains("diameter zone"), "{e}");
    let e = b.err(
        "drawing.add_gdt_frame",
        frame(
            "position",
            json!({"zone": 0.1, "datums": ["A", "B", "C", "D"]}),
        ),
    );
    assert!(e.contains("at most three"), "{e}");
    // a profile can be composite, and the lower row can be taken off again
    let id = b.ok(
        "drawing.add_gdt_frame",
        frame("surface_profile", json!({"zone": 0.1})),
    )["annotation"]
        .as_i64()
        .unwrap();
    assert_eq!(
        b.notes().last().unwrap()["caption"],
        "Profile of a surface 0.5 | 0.1"
    );
    let e = b.err(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"lower": {"zone": 0.9}}}),
    );
    assert!(e.contains("finer zone"), "{e}");
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"lower": null}}),
    );
    assert_eq!(
        b.notes().last().unwrap()["caption"],
        "Profile of a surface 0.5"
    );
    // saved and opened again the frame is the same
    let doc = b.s.active().unwrap().to_owned();
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"lower": {"zone": 0.2, "datums": []}, "zone_form": "UZ", "uz": "0.1"}}),
    );
    let before = b.scene();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "composite", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    assert_eq!(b.scene(), before);
    assert_eq!(
        b.notes().last().unwrap()["caption"],
        "Profile of a surface 0.5 UZ +0.1 | 0.2"
    );
}

// ------------------------------------------------------------------ wave 3C: rest roughness in the title block

fn text_at(scene: &Scene, text: &str) -> Vec<(Pt, f64)> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text {
                text: t,
                at,
                height,
                ..
            } if t == text => Some((*at, *height)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_title_block_shows_the_ra_of_the_all_other_surfaces_symbol_and_follows_it() {
    let mut b = Bench::new("rest-ra");
    let view = b.plate_view();
    // the title block's corner, from a word whose place in the block is known (DRAWN at 114, 32.5)
    let drawn = text_at(&b.scene(), "DRAWN");
    assert_eq!(drawn.len(), 1);
    let origin = (drawn[0].0.0 - 114.0, drawn[0].0.1 - 32.5);
    // nothing to show yet: linking says so, and the field is empty
    let r = b.ok("drawing.link_rest_roughness", json!({}));
    assert_eq!(r["linked"], json!(true));
    assert_eq!(r["already"], json!(false));
    assert!(
        r["warning"]
            .as_str()
            .unwrap()
            .contains("all other surfaces"),
        "{r}"
    );
    let scene = b.scene();
    let label = text_at(&scene, "OTHER SURFACES");
    assert_eq!(label.len(), 1);
    assert!(same(label[0].0, (origin.0 + 62.0, origin.1 + 31.5)) && near(label[0].1, 2.5));
    assert!(text_at(&scene, "Ra 3.2").is_empty());
    // the symbol is put on the sheet: its Ra stands in the title block beside the label
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [0.0, 20.2], "kind": "machining_required", "ra": "3.2",
               "others": true}),
    );
    let scene = b.scene();
    let x = origin.0 + 62.0 + sf_drawing::text_width("OTHER SURFACES", 2.5, false) + 2.0;
    let value = text_at(&scene, "Ra 3.2");
    // (once in the title block, once beside the symbol)
    assert!(
        value
            .iter()
            // (the cell it stands in ends 110 from the block's corner: label and value together
            // are wider than the room there, so the value is lettered smaller to stay inside it,
            // and no more than it has to be)
            .any(|(p, h)| same(*p, (x, origin.1 + 31.5))
                && *h < 3.5
                && *h >= 0.55 * 3.5
                && p.0 + sf_drawing::text_width("Ra 3.2", *h, true) <= origin.0 + 110.0),
        "{value:?} want ({x}, {})",
        origin.1 + 31.5
    );
    // linking again changes nothing
    let r = b.ok("drawing.link_rest_roughness", json!({}));
    assert_eq!(r["already"], json!(true));
    assert_eq!(r["value"], "Ra 3.2");
    assert_eq!(text_at(&b.scene(), "OTHER SURFACES").len(), 1);
    // change the symbol: the title block follows
    let id = b
        .notes()
        .iter()
        .find(|n| n["kind"] == "surface_texture")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    b.ok(
        "drawing.set_symbol",
        json!({"annotation": id, "settings": {"ra": "1.6"}}),
    );
    let scene = b.scene();
    assert!(text_at(&scene, "Ra 3.2").is_empty());
    assert!(
        text_at(&scene, "Ra 1.6")
            .iter()
            .any(|(p, _)| same(*p, (x, origin.1 + 31.5)))
    );
    // a roughness symbol that is not the "all other surfaces" one is not shown there
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": view, "at": [10.0, 20.2], "ra": "0.4"}),
    );
    assert!(
        text_at(&b.scene(), "Ra 0.4")
            .iter()
            .all(|(p, _)| !same(*p, (x, origin.1 + 31.5)))
    );
    // saved and opened again, and then taken out
    let doc = b.s.active().unwrap().to_owned();
    let before = b.scene();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "rest", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    assert_eq!(b.scene(), before);
    let r = b.ok("drawing.link_rest_roughness", json!({"remove": true}));
    assert_eq!(r["linked"], json!(false));
    let scene = b.scene();
    assert!(text_at(&scene, "OTHER SURFACES").is_empty());
    assert!(
        text_at(&scene, "Ra 1.6")
            .iter()
            .all(|(p, _)| !same(*p, (x, origin.1 + 31.5)))
    );
    // the place must be inside the block
    let e = b.err("drawing.link_rest_roughness", json!({"at": [500.0, 5.0]}));
    assert!(e.contains("inside the title block"), "{e}");
}

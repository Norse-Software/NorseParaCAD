#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Text in a sketch: a rigid group of letters held by two points. The expected numbers are worked
//! out here from the font file itself (advance widths, cap height) and from the shoelace formula
//! over the loops the sketch reports, not from the code under test.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const LIBERATION: &[u8] = include_bytes!("../../sf-drawing/fonts/LiberationSans-Regular.ttf");
const NOTO: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    r.call(&mut s, "part.new", json!({}));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap()
}

fn info(r: &CommandRegistry, s: &mut Session, sk: i64) -> Value {
    ok(&run(r, s, "sketch.info", json!({"sketch": sk}))).clone()
}

fn text_entity(i: &Value) -> Value {
    i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == json!("text"))
        .unwrap()
        .clone()
}

fn loops(e: &Value) -> Vec<Vec<[f64; 2]>> {
    e["loops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            l.as_array()
                .unwrap()
                .iter()
                .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
                .collect()
        })
        .collect()
}

/// Signed area by the shoelace formula.
fn shoelace(l: &[[f64; 2]]) -> f64 {
    let n = l.len();
    (0..n)
        .map(|i| l[i][0] * l[(i + 1) % n][1] - l[(i + 1) % n][0] * l[i][1])
        .sum::<f64>()
        / 2.0
}

fn box_of(ls: &[Vec<[f64; 2]>]) -> [f64; 4] {
    let all = ls.iter().flatten();
    [
        all.clone().map(|p| p[0]).fold(f64::MAX, f64::min),
        all.clone().map(|p| p[1]).fold(f64::MAX, f64::min),
        all.clone().map(|p| p[0]).fold(f64::MIN, f64::max),
        all.map(|p| p[1]).fold(f64::MIN, f64::max),
    ]
}

/// Whether a point lies inside a polygon (ray casting).
fn inside(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
    }
    c
}

/// The ink of a text: loops inside an even number of other loops add their area, loops inside an
/// odd number (holes) take theirs away.
fn ink(ls: &[Vec<[f64; 2]>], _outlines: usize) -> f64 {
    ls.iter()
        .enumerate()
        .map(|(i, l)| {
            let depth = ls
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && inside(l[l.len() / 3], o))
                .count();
            let a = shoelace(l).abs();
            if depth % 2 == 0 { a } else { -a }
        })
        .sum()
}

fn add_text(r: &CommandRegistry, s: &mut Session, sk: i64, args: Value) -> Value {
    let mut a = args;
    a["sketch"] = json!(sk);
    run(r, s, "sketch.add_text", a)
}

/// The advance of a string in a font, in font units, and the cap height.
fn advances(font: &[u8], text: &str) -> (f64, f64) {
    let face = ttf_parser::Face::parse(font, 0).unwrap();
    let w: f64 = text
        .chars()
        .map(|c| {
            f64::from(
                face.glyph_hor_advance(face.glyph_index(c).unwrap())
                    .unwrap(),
            )
        })
        .sum();
    (w, f64::from(face.capital_height().unwrap()))
}

#[test]
fn rf_five_millimetres_tall_has_the_width_of_its_advances_and_the_ink_of_its_loops() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let made = add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "RF", "at": [3, 4], "height": 5}),
    );
    let t = &ok(&made)["text"];
    let (w, cap) = advances(LIBERATION, "RF");
    assert!(near(t["width"].as_f64().unwrap(), w * 5.0 / cap), "{t}");
    assert_eq!(t["letters"], json!(2));
    let e = text_entity(&info(&r, &mut s, sk));
    let ls = loops(&e);
    // the R has one hole: three loops in all
    assert_eq!(ls.len(), 3);
    let [x0, y0, x1, y1] = box_of(&ls);
    // both letters have a flat top at the cap height and sit on the baseline
    assert!(
        (y0 - 4.0).abs() < 1e-6 && (y1 - 9.0).abs() < 1e-6,
        "{y0} {y1}"
    );
    assert!(
        x0 > 3.0 && x0 < 4.5 && x1 < 3.0 + w * 5.0 / cap,
        "{x0} {x1}"
    );
    // the regions the profile sees are the two letters, the R with its hole
    let regions = ok(&run(&r, &mut s, "part.regions", json!({"sketch": sk})))["regions"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(regions.len(), 2, "{regions:?}");
    let area: f64 = regions.iter().map(|g| g["area"].as_f64().unwrap()).sum();
    assert!(near(area, ink(&ls, 2)), "{area} against {}", ink(&ls, 2));
}

#[test]
fn engraving_rf_five_tall_half_a_millimetre_deep_removes_its_area_times_the_depth() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
    let before = total_volume(&r, &mut s);
    let sk = new_sketch(&r, &mut s);
    ok(&add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "RF", "at": [5, 12], "height": 5}),
    ));
    let ls = loops(&text_entity(&info(&r, &mut s, sk)));
    let [x0, y0, x1, y1] = box_of(&ls);
    let v = run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": [20, 15, 20]}, "depth": 0.5, "mode": "engrave"}),
    );
    ok(&v);
    let removed = before - total_volume(&r, &mut s);
    assert!(removed > 0.0);
    assert!(removed < (x1 - x0) * (y1 - y0) * 0.5, "{removed}");
    assert!(
        near(removed, ink(&ls, 2) * 0.5),
        "{removed} against {}",
        ink(&ls, 2) * 0.5
    );
    // raised instead: the same volume is added
    let (r2, mut s2) = setup();
    ok(&run(
        &r2,
        &mut s2,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
    let sk2 = new_sketch(&r2, &mut s2);
    ok(&add_text(
        &r2,
        &mut s2,
        sk2,
        json!({"text": "RF", "at": [5, 12], "height": 5}),
    ));
    ok(&run(
        &r2,
        &mut s2,
        "feature.add_emboss",
        json!({"sketch_id": sk2, "face": {"near": [20, 15, 20]}, "depth": 0.5}),
    ));
    assert!(near(total_volume(&r2, &mut s2) - before, ink(&ls, 2) * 0.5));
}

fn total_volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

#[test]
fn a_text_extrudes_to_its_ink_times_the_length() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    ok(&add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "Oi", "at": [0, 0], "height": 8}),
    ));
    let ls = loops(&text_entity(&info(&r, &mut s, sk)));
    // O (outline and hole), i (stem and dot): four outlines' worth of loops, one hole
    assert_eq!(ls.len(), 4);
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 3}),
    ));
    assert!(
        near(total_volume(&r, &mut s), ink(&ls, 3) * 3.0),
        "{}",
        total_volume(&r, &mut s)
    );
}

#[test]
fn the_text_is_three_degrees_of_freedom_and_follows_a_horizontal_constraint() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let before = info(&r, &mut s, sk)["status"]["degrees_of_freedom"]
        .as_u64()
        .unwrap();
    let made = add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "Fe", "at": [10, 10], "height": 6, "angle_deg": 30}),
    );
    let id = ok(&made)["entities"][0].as_u64().unwrap();
    let after = info(&r, &mut s, sk)["status"]["degrees_of_freedom"]
        .as_u64()
        .unwrap();
    assert_eq!(after - before, 3, "position and turn");
    let e0 = text_entity(&info(&r, &mut s, sk));
    let [ax, ay] = [
        e0["from"][0].as_f64().unwrap(),
        e0["from"][1].as_f64().unwrap(),
    ];
    let [bx, by] = [e0["to"][0].as_f64().unwrap(), e0["to"][1].as_f64().unwrap()];
    assert!(near((bx - ax).hypot(by - ay), 6.0));
    assert!(near((by - ay).atan2(bx - ax).to_degrees(), 30.0));
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "horizontal", "entities": [id]}),
    ));
    let e1 = text_entity(&info(&r, &mut s, sk));
    assert!((e1["to"][1].as_f64().unwrap() - e1["from"][1].as_f64().unwrap()).abs() < 1e-6);
    // the letters lie along x now: the box is as wide as the text and as tall as the cap (e has no ascender)
    let ls = loops(&e1);
    let [x0, y0, x1, y1] = box_of(&ls);
    let (w, cap) = advances(LIBERATION, "Fe");
    assert!(x1 - x0 < w * 6.0 / cap && x1 - x0 > 0.8 * w * 6.0 / cap);
    assert!(
        (y1 - y0 - 6.0).abs() < 0.5 && y1 - y0 >= 6.0 - 1e-6,
        "{y0} {y1}"
    );
    // holding the start of the baseline finishes it: nothing of the text is free any more
    let start = ok(&made)["points"][0].as_u64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "fix", "points": [start]}),
    ));
    let done = info(&r, &mut s, sk)["status"]["degrees_of_freedom"]
        .as_u64()
        .unwrap();
    assert_eq!(done, before);
}

#[test]
fn height_string_and_font_are_edited_and_the_handle_follows() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let made = add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "F", "at": [0, 0], "height": 5}),
    );
    let id = ok(&made)["entities"][0].as_u64().unwrap();
    let a1 = ink(&loops(&text_entity(&info(&r, &mut s, sk))), 1);
    ok(&run(
        &r,
        &mut s,
        "sketch.set_text",
        json!({"sketch": sk, "entity": id, "height": 10}),
    ));
    let e = text_entity(&info(&r, &mut s, sk));
    // twice as tall: four times the ink; the handle is a text height away
    assert!(near(ink(&loops(&e), 1), 4.0 * a1));
    assert!(near(
        e["to"][0]
            .as_f64()
            .unwrap()
            .hypot(e["to"][1].as_f64().unwrap()),
        10.0
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.set_text",
        json!({"sketch": sk, "entity": id, "text": "FF", "font": "Noto Sans"}),
    ));
    let e = text_entity(&info(&r, &mut s, sk));
    let (w, cap) = advances(NOTO, "FF");
    assert!(near(e["width"].as_f64().unwrap(), w * 10.0 / cap));
    assert_eq!(e["letters"], json!(2));
}

#[test]
fn italic_slants_twelve_degrees_and_bad_requests_are_refused() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    ok(&add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "F", "at": [0, 0], "height": 5}),
    ));
    let upright = box_of(&loops(&text_entity(&info(&r, &mut s, sk))));
    let sk2 = new_sketch(&r, &mut s);
    ok(&add_text(
        &r,
        &mut s,
        sk2,
        json!({"text": "F", "at": [0, 0], "height": 5, "italic": true}),
    ));
    let slanted = box_of(&loops(&text_entity(&info(&r, &mut s, sk2))));
    // the top bar's right end stands at the cap height, so it moves right by 5 tan 12
    assert!((slanted[2] - upright[2] - 5.0 * 12.0_f64.to_radians().tan()).abs() < 1e-3);
    assert!(near(slanted[3], upright[3]));
    for bad in [
        json!({"text": "A", "at": [0, 0], "height": 5, "font": "Noto Sans", "bold": true}),
        json!({"text": "A", "at": [0, 0], "height": 5, "font": "Comic"}),
        json!({"text": "  ", "at": [0, 0], "height": 5}),
        json!({"text": "A", "at": [0, 0], "height": 0}),
        json!({"text": "A", "at": [0, 0], "height": -2}),
    ] {
        assert_eq!(
            add_text(&r, &mut s, sk, bad.clone())["ok"],
            json!(false),
            "{bad}"
        );
    }
    // bold is a wider face
    let sk3 = new_sketch(&r, &mut s);
    let plain = ok(&add_text(
        &r,
        &mut s,
        sk3,
        json!({"text": "Hi", "at": [0, 0], "height": 5}),
    ))["text"]["width"]
        .as_f64()
        .unwrap();
    let bold = ok(&add_text(
        &r,
        &mut s,
        sk3,
        json!({"text": "Hi", "at": [0, 20], "height": 5, "bold": true}),
    ))["text"]["width"]
        .as_f64()
        .unwrap();
    assert!(bold > plain);
}

#[test]
fn a_second_line_stands_below_the_first() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    ok(&add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "F\nF", "at": [0, 0], "height": 5}),
    ));
    let ls = loops(&text_entity(&info(&r, &mut s, sk)));
    assert_eq!(ls.len(), 2);
    let [_, y0, _, y1] = box_of(&ls);
    assert!(y1 > 4.99 && y0 < -5.0, "{y0} {y1}");
}

#[test]
fn a_long_text_costs_the_solver_nothing_and_survives_undo_redo_save_and_reopen() {
    let d = std::env::temp_dir().join(format!("sf-sketch-text-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (r, mut s) = setup();
    s.project_dir = Some(d);
    let sk = new_sketch(&r, &mut s);
    let long = "The quick brown fox jumps over the lazy dog. ".repeat(12);
    let t = std::time::Instant::now();
    ok(&add_text(
        &r,
        &mut s,
        sk,
        json!({"text": long, "at": [0, 0], "height": 4}),
    ));
    let i = info(&r, &mut s, sk);
    // the unknowns are the text's two points and the origin's: nothing per letter
    assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    assert!(i["points"].as_array().unwrap().len() <= 3);
    let before = loops(&text_entity(&i)).len();
    assert!(before > 400);
    // undo takes it away, redo brings it back
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(
        info(&r, &mut s, sk)["entities"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["kind"] != json!("text"))
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(loops(&text_entity(&info(&r, &mut s, sk))).len(), before);
    ok(&run(&r, &mut s, "document.save", json!({"path": "text"})));
    let opened = run(&r, &mut s, "document.open", json!({"path": "text.sforge"}));
    let doc = ok(&opened)["doc"].as_str().unwrap().to_owned();
    let again = ok(&run(
        &r,
        &mut s,
        "sketch.info",
        json!({"doc": doc, "sketch": sk}),
    ))
    .clone();
    let e = text_entity(&again);
    assert_eq!(e["text"], json!(long));
    assert!(near(e["height"].as_f64().unwrap(), 4.0));
    assert_eq!(loops(&e).len(), before);
}

#[test]
fn noto_sans_letters_with_several_holes_extrude_to_their_ink_too() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    ok(&add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "B8&g@", "at": [0, 0], "height": 7, "font": "Noto Sans", "italic": true}),
    ));
    let ls = loops(&text_entity(&info(&r, &mut s, sk)));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 2}),
    ));
    assert!(
        near(total_volume(&r, &mut s), ink(&ls, 0) * 2.0),
        "{} {}",
        total_volume(&r, &mut s),
        ink(&ls, 0) * 2.0
    );
}

#[test]
fn a_text_beside_a_rectangle_is_a_region_of_its_own() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [30, 20]}),
    ));
    ok(&add_text(
        &r,
        &mut s,
        sk,
        json!({"text": "FE", "at": [40, 0], "height": 6}),
    ));
    let regions = ok(&run(&r, &mut s, "part.regions", json!({"sketch": sk})))["regions"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(regions.len(), 3, "the rectangle and the two letters");
    assert!(
        regions
            .iter()
            .any(|g| near(g["area"].as_f64().unwrap(), 600.0))
    );
}

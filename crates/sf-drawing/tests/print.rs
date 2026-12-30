#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Printing a drawing: the sheets chosen, the page and the scale, and above all that a length on
//! the sheet is the length on the paper. The PDF is read back here by a small reader of its own
//! (the numbers before `cm`, and the `m` and `l` pairs), with the points-to-millimetres factor
//! written out by hand, and the expected sizes worked out on paper.

use indexmap::IndexMap;
use serde_json::json;
use sf_drawing::{
    Context, Drawing, Item, PaintOptions, Polyline, PrintScale, PrintSetup, Projection, Scene,
    State, Turn, ViewState, paint, paper_named, parse_range, parse_scale, plan_page,
    to_pdf_printed,
};

/// A3 sheet with one base view at 1:1 of a 100 x 60 plate.
fn sheet_scene() -> Scene {
    let model = json!({"next_id": 100, "properties": {"Title": "Plate"},
        "sheets": [{"id": 1, "size": "A3", "views": [{"id": 1, "kind": "base", "x": 210.0, "y": 150.0, "name": "Front", "scale": 1.0}]}]});
    let doc = Drawing::from_model(model.as_object().unwrap());
    let rect = vec![
        (-50.0, -30.0),
        (50.0, -30.0),
        (50.0, 30.0),
        (-50.0, 30.0),
        (-50.0, -30.0),
    ];
    let mut state = State::new();
    state.insert(
        1,
        ViewState {
            projection: Some(Projection {
                lines: vec![Polyline {
                    points: rect,
                    kind: "visible".into(),
                }],
                bounds: (-50.0, -30.0, 50.0, 30.0),
                ..Projection::default()
            }),
            ..ViewState::default()
        },
    );
    let ctx = Context {
        file_name: "T.ddat".into(),
        today: "2026-12-21".into(),
    };
    paint(
        &doc,
        &doc.sheets[0],
        &state,
        &ctx,
        &IndexMap::new(),
        &PaintOptions::default(),
    )
}

/// Longest horizontal stroke on the sheet that is exactly the plate's 100 mm width, in mm.
fn plate_edges(scene: &Scene) -> usize {
    let mut found = 0;
    for item in &scene.items {
        let pts: Vec<(f64, f64)> = match item {
            Item::Line { a, b, .. } => vec![*a, *b],
            Item::Path { points, .. } | Item::Polygon { points, .. } => points.clone(),
            _ => vec![],
        };
        for w in pts.windows(2) {
            if (w[0].1 - w[1].1).abs() < 1e-9 && ((w[0].0 - w[1].0).abs() - 100.0).abs() < 1e-6 {
                found += 1;
            }
        }
    }
    found
}

/// What a PDF reader would do with the first page: the matrix before `cm`, and every stroke as
/// `x1 y1 m x2 y2 l`, in points.
type Stroke = ((f64, f64), (f64, f64));

fn read_page(pdf: &[u8]) -> ([f64; 6], Vec<Stroke>) {
    let text = String::from_utf8_lossy(pdf).into_owned();
    let tok: Vec<&str> = text.split_whitespace().collect();
    let cm = tok.iter().position(|t| *t == "cm").expect("a matrix");
    let mut m = [0.0; 6];
    for (k, v) in m.iter_mut().enumerate() {
        *v = tok[cm - 6 + k].parse().unwrap();
    }
    let mut strokes = Vec::new();
    for i in 5..tok.len() {
        if tok[i] == "l" && tok[i - 3] == "m" {
            let p: Vec<Option<f64>> = [i - 5, i - 4, i - 2, i - 1]
                .iter()
                .map(|&k| tok[k].parse().ok())
                .collect();
            if let [Some(a), Some(b), Some(c), Some(d)] = p[..] {
                strokes.push(((a, b), (c, d)));
            }
        }
    }
    (m, strokes)
}

/// Lengths on the paper in millimetres of the horizontal strokes, the matrix applied.
fn paper_lengths(pdf: &[u8]) -> Vec<f64> {
    let (m, strokes) = read_page(pdf);
    let pt_per_mm = 72.0 / 25.4;
    strokes
        .iter()
        .filter(|(a, b)| (a.1 - b.1).abs() < 1e-6)
        .map(|(a, b)| (b.0 - a.0).abs() * m[0] / pt_per_mm)
        .collect()
}

fn setup(paper: &str, scale: PrintScale) -> PrintSetup {
    PrintSetup {
        paper: paper_named(paper).unwrap(),
        turn: Turn::Auto,
        margin: 10.0,
        scale,
        check_mark: false,
    }
}

fn has(lengths: &[f64], mm: f64, tol: f64) -> bool {
    lengths.iter().any(|l| (l - mm).abs() <= tol)
}

#[test]
fn a_100_mm_edge_prints_as_100_mm_at_true_size() {
    let scene = sheet_scene();
    assert!(plate_edges(&scene) >= 2, "the sheet has the 100 mm edges");
    let plan = plan_page(
        (scene.width, scene.height),
        &setup("A3", PrintScale::Factor(1.0)),
    );
    let pdf = to_pdf_printed(std::slice::from_ref(&scene), &[plan], "Plate");
    let lens = paper_lengths(&pdf);
    assert!(has(&lens, 100.0, 0.1), "{lens:?}");
    // the page is A3 landscape: 420 x 297 mm = 1190.551 x 841.89 points
    assert!(String::from_utf8_lossy(&pdf).contains("/MediaBox [0 0 1190.551 841.89]"));
}

#[test]
fn half_scale_and_fit_follow_the_numbers_worked_out_by_hand() {
    let scene = sheet_scene();
    // 1:2 on A4 landscape: the 100 mm edge is 50 mm
    let half = plan_page((420.0, 297.0), &setup("A4", PrintScale::Factor(0.5)));
    let lens = paper_lengths(&to_pdf_printed(std::slice::from_ref(&scene), &[half], "P"));
    assert!(has(&lens, 50.0, 0.05), "{lens:?}");
    // fit A3 onto A4 with 10 mm margins: min(277 / 420, 190 / 297) = 0.63973
    let fit = plan_page((420.0, 297.0), &setup("A4", PrintScale::Fit));
    assert!((fit.scale - 190.0 / 297.0).abs() < 1e-9, "{}", fit.scale);
    assert!(!fit.cropped);
    let lens = paper_lengths(&to_pdf_printed(std::slice::from_ref(&scene), &[fit], "P"));
    assert!(has(&lens, 100.0 * 190.0 / 297.0, 0.05), "{lens:?}");
}

#[test]
fn the_sheet_is_centred_and_a_too_large_one_says_it_is_cut() {
    // 1:1 of A3 on A4: 420 x 297 on 297 x 210 is cut; centred means the offset is half the surplus
    let p = plan_page((420.0, 297.0), &setup("A4", PrintScale::Factor(1.0)));
    assert!(p.cropped);
    assert!((p.offset.0 - (297.0 - 420.0) / 2.0).abs() < 1e-9);
    assert!((p.offset.1 - (210.0 - 297.0) / 2.0).abs() < 1e-9);
    // A4 portrait sheet 210 x 297 on A4 portrait at 1:1 with 10 mm margins is also cut: 210 > 190
    let p = plan_page((210.0, 297.0), &setup("A4", PrintScale::Factor(1.0)));
    assert!(p.cropped && (p.page.0 - 210.0).abs() < 1e-9 && (p.page.1 - 297.0).abs() < 1e-9);
    // with no margin it fits exactly
    let mut s = setup("A4", PrintScale::Factor(1.0));
    s.margin = 0.0;
    assert!(!plan_page((210.0, 297.0), &s).cropped);
}

#[test]
fn orientation_follows_the_sheet_unless_it_is_told() {
    let s = setup("A4", PrintScale::Fit);
    assert_eq!(plan_page((420.0, 297.0), &s).page, (297.0, 210.0));
    assert_eq!(plan_page((297.0, 420.0), &s).page, (210.0, 297.0));
    let mut forced = s.clone();
    forced.turn = Turn::Portrait;
    assert_eq!(plan_page((420.0, 297.0), &forced).page, (210.0, 297.0));
    forced.turn = Turn::Landscape;
    assert_eq!(plan_page((297.0, 420.0), &forced).page, (297.0, 210.0));
}

#[test]
fn ranges_and_scales_are_read_the_way_they_are_written() {
    assert_eq!(parse_range("1-3,5", 5).unwrap(), vec![0, 1, 2, 4]);
    assert_eq!(parse_range("2, 2, 1", 3).unwrap(), vec![1, 0]);
    assert!(parse_range("4", 3).is_err());
    assert!(parse_range("0", 3).is_err());
    assert!(parse_range("3-2", 3).is_err());
    assert!(parse_range("", 3).is_err());
    assert_eq!(parse_scale("fit").unwrap(), PrintScale::Fit);
    assert_eq!(parse_scale("1:1").unwrap(), PrintScale::Factor(1.0));
    assert_eq!(parse_scale("1:2").unwrap(), PrintScale::Factor(0.5));
    assert_eq!(parse_scale("2:1").unwrap(), PrintScale::Factor(2.0));
    assert_eq!(parse_scale("25%").unwrap(), PrintScale::Factor(0.25));
    assert_eq!(parse_scale("0,5").unwrap(), PrintScale::Factor(0.5));
    assert!(
        parse_scale("0").is_err() && parse_scale("1:0").is_err() && parse_scale("big").is_err()
    );
}

#[test]
fn the_check_bar_is_100_mm_at_any_scale() {
    let scene = sheet_scene();
    let mut s = setup("A4", PrintScale::Fit);
    s.check_mark = true;
    let plan = plan_page((420.0, 297.0), &s);
    let pdf = to_pdf_printed(std::slice::from_ref(&scene), &[plan], "P");
    // the bar is outside the scaled part: its stroke is read with scale 1
    let (_, strokes) = read_page(&pdf);
    let last = strokes
        .iter()
        .rev()
        .find(|(a, b)| (a.1 - b.1).abs() < 1e-6 && (b.0 - a.0).abs() > 100.0)
        .expect("the bar");
    assert!(((last.1.0 - last.0.0) / (72.0 / 25.4) - 100.0).abs() < 0.01);
}

#[test]
fn two_sheets_are_two_pages() {
    let scene = sheet_scene();
    let p = plan_page((420.0, 297.0), &setup("A3", PrintScale::Fit));
    let pdf = to_pdf_printed(&[scene.clone(), scene], &[p.clone(), p], "P");
    assert!(String::from_utf8_lossy(&pdf).contains("/Count 2"));
}

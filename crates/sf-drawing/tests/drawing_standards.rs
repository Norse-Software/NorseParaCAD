#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drawing standards, styles, templates and title blocks. The expected numbers are taken from the
//! standards' own tables and worked out here, not read back from the code:
//!
//! * ISO 128-20: widths 0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1, 1.4, 2 (each about the square root of
//!   two times the one before); thick twice thin; a dash is 12 widths, a gap 3 widths, a long
//!   dash 24, a dot half a width. Line group 0.5 (ISO 128-24): thick 0.5, thin 0.25, so a hidden
//!   line is dashes of 12 x 0.25 = 3 mm with gaps of 3 x 0.25 = 0.75 mm.
//! * ISO 3098: heights 1.8, 2.5, 3.5, 5, 7, 10, 14, 20; the stroke of type B lettering is h / 10.
//! * ASME Y14.2: hidden dashes 3 mm long with 1 mm gaps whatever the width; thick 0.6, thin 0.3;
//!   arrowheads 3 long and 1 wide.
//! * DIN 406-11: arrowhead opening 15 degrees; with a length of 2.5 the back is
//!   2 x 2.5 x tan 7.5 = 0.6582 wide; the decimal sign is a comma.

use indexmap::IndexMap;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::standards::{self, ARROWS, LINE_TYPES};
use sf_drawing::{
    Context, Drawing, Item, PaintOptions, Pen, Polyline, Projection, Scene, State, ViewState, paint,
};

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ------------------------------------------------------------------ the tables

#[test]
fn iso_line_widths_and_text_heights_are_the_tables_of_iso_128_and_iso_3098() {
    let iso = standards::standard("ISO").unwrap();
    // typed from the tables
    let widths = [0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0];
    let heights = [1.8, 2.5, 3.5, 5.0, 7.0, 10.0, 14.0, 20.0];
    assert_eq!(iso.line_widths, widths);
    assert_eq!(iso.text_heights, heights);
    // each step is the square root of two, as rounded in the standard (within 4 %)
    for pair in widths.windows(2).chain(heights.windows(2)) {
        let r = pair[1] / pair[0];
        assert!((r / 2f64.sqrt() - 1.0).abs() < 0.04, "{pair:?}: {r}");
    }
    // line group 0.5: thick 0.5, thin half of it, text 3.5, lettering stroke h / 10
    assert_eq!((iso.thick, iso.thin), (0.5, 0.25));
    assert!(near(iso.thick / iso.thin, 2.0, 1e-12));
    assert_eq!(iso.text_height, 3.5);
    assert!(near(iso.lettering, 3.5 / 10.0, 1e-12));
    // every width and height the standard uses is one of its own series
    for w in [iso.thick, iso.thin, iso.border, iso.lettering] {
        assert!(widths.contains(&w), "{w}");
    }
    for h in [
        iso.text_height,
        iso.dimension_text,
        iso.label_text,
        iso.title_text,
    ] {
        assert!(heights.contains(&h), "{h}");
    }
    // the frame at least 0.7 (ISO 5457)
    assert!(iso.border >= 0.7);
    assert_eq!(iso.angle, "first");
}

#[test]
fn the_styles_of_each_standard_have_the_widths_and_heights_of_its_tables() {
    let iso = standards::styles_of(&standards::standard("ISO").unwrap());
    // (role, width, line type) as the line group 0.5 gives them
    for (role, w, t) in [
        ("visible", 0.5, "continuous"),
        ("hidden", 0.25, "dashed"),
        ("centre", 0.25, "chain"),
        ("dimension", 0.25, "continuous"),
        ("hatch", 0.25, "continuous"),
        ("border", 0.7, "continuous"),
    ] {
        assert_eq!(iso[role].line_width, w, "{role}");
        assert_eq!(standards::line_type_of(&iso[role]), Some(t), "{role}");
    }
    let ansi = standards::styles_of(&standards::standard("ANSI").unwrap());
    assert_eq!(ansi["visible"].line_width, 0.6);
    assert_eq!(ansi["hidden"].line_width, 0.3);
    assert_eq!(ansi["text"].text_height, 3.0);
    assert_eq!(ansi["section"].text_height, 6.0);
    let din = standards::styles_of(&standards::standard("DIN").unwrap());
    assert_eq!(din["visible"].line_width, 0.5);
    assert_eq!(din["dimension"].extra["decimal_separator"], json!(","));
    assert_eq!(standards::standard("ANSI").unwrap().angle, "third");
    assert_eq!(standards::standard("DIN").unwrap().angle, "first");
    assert!(standards::standard("JIS").is_none());
}

#[test]
fn line_type_patterns_are_iso_multiples_of_the_width_and_ansi_millimetres() {
    // ISO 128-20 elements as multiples of d
    assert_eq!(standards::dash("ISO", "dashed", 0.25), vec![12.0, 3.0]);
    assert_eq!(
        standards::dash("ISO", "chain", 0.25),
        vec![24.0, 3.0, 0.5, 3.0]
    );
    assert_eq!(
        standards::dash("DIN", "double_chain", 0.5),
        vec![24.0, 3.0, 0.5, 3.0, 0.5, 3.0]
    );
    assert!(standards::dash("ISO", "continuous", 0.5).is_empty());
    // ANSI: 3 mm dashes and 1 mm gaps, so at 0.3 wide 10 and 3.33 widths, at 0.6 wide 5 and 1.67
    for w in [0.3, 0.6] {
        let d = standards::dash("ANSI", "dashed", w);
        assert!(
            near(d[0] * w, 3.0, 1e-12) && near(d[1] * w, 1.0, 1e-12),
            "{w}: {d:?}"
        );
    }
    assert_eq!(LINE_TYPES.len(), 5);
    assert_eq!(ARROWS.len(), 5);
}

// ------------------------------------------------------------------ painted

fn ctx() -> Context {
    Context {
        file_name: "T.ddat".into(),
        today: "2026-12-21".into(),
    }
}

fn drawing_with(annotations: Value) -> Drawing {
    let model = json!({"next_id": 100, "properties": {"Date": "2026-12-21"}, "sheets": [{
        "id": 1, "size": "A3", "views": [{"id": 1, "kind": "base", "x": 100.0, "y": 150.0}],
        "annotations": annotations, "parts_lists": []}]});
    Drawing::from_model(model.as_object().unwrap())
}

fn state_with_hidden() -> State {
    let mut st = State::new();
    st.insert(
        1,
        ViewState {
            projection: Some(Projection {
                lines: vec![
                    Polyline {
                        points: vec![(-30.0, -10.0), (30.0, -10.0)],
                        kind: "visible".into(),
                    },
                    Polyline {
                        points: vec![(-20.0, 0.0), (20.0, 0.0)],
                        kind: "hidden".into(),
                    },
                ],
                bounds: (-30.0, -10.0, 30.0, 10.0),
                ..Projection::default()
            }),
            ..ViewState::default()
        },
    );
    st
}

fn scene(d: &Drawing, st: &State) -> Scene {
    paint(
        d,
        &d.sheets[0],
        st,
        &ctx(),
        &IndexMap::new(),
        &PaintOptions::default(),
    )
}

/// The pen of the path drawn along (-20, 0) to (20, 0) of the view (the hidden line).
fn hidden_pen(s: &Scene) -> Pen {
    s.items
        .iter()
        .find_map(|i| match i {
            Item::Path { points, pen, .. }
                if points.len() == 2 && near((points[1].0 - points[0].0).abs(), 40.0, 1e-9) =>
            {
                Some(pen.clone())
            }
            _ => None,
        })
        .expect("the hidden line")
}

#[test]
fn hidden_lines_are_dashed_as_the_standard_says_on_paper() {
    let st = state_with_hidden();
    let mut d = drawing_with(json!([]));
    standards::apply_standard(&mut d, &standards::standard("ISO").unwrap());
    let p = hidden_pen(&scene(&d, &st));
    // 0.25 wide, dashes 12 x 0.25 = 3 mm, gaps 3 x 0.25 = 0.75 mm
    assert_eq!(p.width, 0.25);
    assert!(
        near(p.dash[0] * p.width, 3.0, 1e-12) && near(p.dash[1] * p.width, 0.75, 1e-12),
        "{p:?}"
    );

    standards::apply_standard(&mut d, &standards::standard("ANSI").unwrap());
    let p = hidden_pen(&scene(&d, &st));
    // 0.3 wide, dashes 3 mm, gaps 1 mm
    assert_eq!(p.width, 0.3);
    assert!(
        near(p.dash[0] * p.width, 3.0, 1e-9) && near(p.dash[1] * p.width, 1.0, 1e-9),
        "{p:?}"
    );

    // a drawing that never had a standard put on it draws the dashes it always drew
    let p = hidden_pen(&scene(&drawing_with(json!([])), &st));
    assert_eq!(p.dash, vec![4.0, 3.0]);
}

/// The arrowheads of a painted sheet: (length from the tip to the middle of the back, width of
/// the back), for the filled triangles.
fn heads(s: &Scene) -> Vec<(f64, f64)> {
    s.items
        .iter()
        .filter_map(|i| match i {
            Item::Polygon { points, .. } if points.len() == 3 => {
                let tip = points[0];
                let mid = (
                    (points[1].0 + points[2].0) / 2.0,
                    (points[1].1 + points[2].1) / 2.0,
                );
                Some((
                    (tip.0 - mid.0).hypot(tip.1 - mid.1),
                    (points[1].0 - points[2].0).hypot(points[1].1 - points[2].1),
                ))
            }
            _ => None,
        })
        .collect()
}

fn dimension_60() -> Value {
    json!([{"id": 5, "kind": "linear", "view": 1, "points": [[0, 0], [60, 20]], "offset": [0, 8]}])
}

#[test]
fn ansi_arrowheads_are_three_long_and_one_wide() {
    let mut d = drawing_with(dimension_60());
    standards::apply_standard(&mut d, &standards::standard("ANSI").unwrap());
    let h = heads(&scene(&d, &State::new()));
    assert_eq!(h.len(), 2);
    for (l, w) in h {
        assert!(near(l, 3.0, 1e-9) && near(w, 1.0, 1e-9), "{l} {w}");
    }
}

#[test]
fn din_arrowheads_open_fifteen_degrees_and_dimensions_use_a_decimal_comma() {
    let note = json!([{"id": 5, "kind": "linear", "view": 1, "points": [[0, 0], [12.5, 0]], "offset": [0, 8]}]);
    let mut d = drawing_with(note);
    standards::apply_standard(&mut d, &standards::standard("DIN").unwrap());
    let s = scene(&d, &State::new());
    let h = heads(&s);
    assert_eq!(h.len(), 2);
    let back = 2.0 * 2.5 * 7.5f64.to_radians().tan();
    for (l, w) in h {
        assert!(
            near(l, 2.5, 1e-9) && near(w, back, 1e-9),
            "{l} {w} (want {back})"
        );
    }
    let words: Vec<&str> = s
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(words.contains(&"12,5"), "{words:?}");
    assert!(!words.contains(&"12.5"), "{words:?}");
}

#[test]
fn other_arrowheads_are_open_strokes_or_a_dot() {
    let mut d = drawing_with(dimension_60());
    let iso = standards::standard("ISO").unwrap();
    standards::apply_standard(&mut d, &iso);
    let size = iso.arrow_length;
    for (kind, want) in [
        ("open", "open triangle"),
        ("oblique", "stroke"),
        ("dot", "dot"),
    ] {
        d.styles
            .get_mut("dimension")
            .unwrap()
            .extra
            .insert("arrow".into(), json!(kind));
        let s = scene(&d, &State::new());
        match kind {
            "open" => {
                // two unfilled triangles, as long as the filled ones
                let open: Vec<_> = s
                    .items
                    .iter()
                    .filter(|i| matches!(i, Item::Polygon { brush: None, .. }))
                    .collect();
                assert_eq!(open.len(), 2, "{want}");
                assert!(heads(&s).iter().all(|(l, _)| near(*l, size, 1e-9)));
            }
            "oblique" => {
                // a stroke through each end, `size` long at 45 degrees: no triangles left
                assert!(heads(&s).is_empty(), "{want}");
                let strokes = s
                    .items
                    .iter()
                    .filter(|i| match i {
                        Item::Line { a, b, .. } => {
                            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                            near(dx.hypot(dy), size, 1e-9) && near(dx.abs(), dy.abs(), 1e-9)
                        }
                        _ => false,
                    })
                    .count();
                assert_eq!(strokes, 2, "{want}");
            }
            _ => {
                // a filled dot of a quarter of the length in radius at each end
                let dots = s
                    .items
                    .iter()
                    .filter(|i| matches!(i, Item::Ellipse { rx, brush: Some(_), .. } if near(*rx, size / 4.0, 1e-9)))
                    .count();
                assert_eq!(dots, 2, "{want}");
            }
        }
    }
}

// ------------------------------------------------------------------ the commands

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: std::path::PathBuf,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-dwgstd-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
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

    fn folder(&self, sub: &str) -> String {
        self.dir.join(sub).display().to_string()
    }

    fn texts(&mut self, doc: &str) -> Vec<String> {
        let (scene, _) = sf_drawing::commands::active_sheet(&mut self.s, doc).unwrap();
        scene
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_standard_is_put_on_a_drawing_changed_saved_and_put_on_another() {
    let mut b = Bench::new("styles");
    let styles = b.folder("styles");
    let d1 = b.ok("drawing.new", json!({"title": "One"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = b.ok("drawing.set_standard", json!({"standard": "ANSI"}));
    assert_eq!(r["angle"], json!("third"));
    assert_eq!(r["styles"]["hidden"]["line_width"], json!(0.3));
    // arrow length as drawn: 3 (ANSI)
    assert!(near(
        r["styles"]["dimension"]["arrow_length"].as_f64().unwrap(),
        3.0,
        1e-9
    ));
    // change the hidden lines: wider, and the ANSI pattern stays 3 mm and 1 mm at the new width
    let r = b.ok(
        "drawing.set_style",
        json!({"style": "hidden", "line_width": 0.5, "line_type": "dashed"}),
    );
    let dash: Vec<f64> = r["styles"]["hidden"]["dash"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(
        near(dash[0] * 0.5, 3.0, 1e-9) && near(dash[1] * 0.5, 1.0, 1e-9),
        "{dash:?}"
    );
    b.ok(
        "drawing.set_style",
        json!({"style": "dimension", "arrow": "open", "decimal_separator": ","}),
    );
    // refused: no such style, a width out of range, an arrowhead on a line style
    assert!(
        b.err("drawing.set_style", json!({"style": "wiggly"}))
            .contains("visible")
    );
    assert!(
        b.err(
            "drawing.set_style",
            json!({"style": "visible", "line_width": 9})
        )
        .contains("0.05")
    );
    assert!(
        b.err(
            "drawing.set_style",
            json!({"style": "visible", "arrow": "dot"})
        )
        .contains("dimension")
    );
    assert!(
        b.err(
            "drawing.set_style",
            json!({"style": "visible", "line_type": "zigzag"})
        )
        .contains("dashed")
    );
    assert!(
        b.err("drawing.set_standard", json!({"standard": "Nothing"}))
            .contains("ISO")
    );
    // saved as the user's own, under a name a standard does not have
    assert!(
        b.err(
            "drawing.style_save",
            json!({"name": "ISO", "folder": styles})
        )
        .contains("standard")
    );
    b.ok(
        "drawing.style_save",
        json!({"name": "Workshop", "folder": styles}),
    );
    assert!(
        b.err(
            "drawing.style_save",
            json!({"name": "Workshop", "folder": styles})
        )
        .contains("overwrite")
    );
    let list = b.ok("drawing.standard_list", json!({"folder": styles}));
    assert_eq!(list["style_sets"][0]["name"], json!("Workshop"));
    assert_eq!(list["style_sets"][0]["base"], json!("ANSI"));
    assert_eq!(list["drawing"]["style_name"], json!("Workshop"));
    assert_eq!(list["standards"].as_array().unwrap().len(), 3);
    // another drawing takes the whole set: third angle, the wider hidden line, open arrows
    let d2 = b.ok("drawing.new", json!({"title": "Two"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(d1, d2);
    let r = b.ok(
        "drawing.set_standard",
        json!({"doc": d2, "standard": "Workshop", "folder": styles}),
    );
    assert_eq!(r["angle"], json!("third"));
    assert_eq!(r["styles"]["hidden"]["line_width"], json!(0.5));
    assert_eq!(r["styles"]["dimension"]["arrow"], json!("open"));
    assert_eq!(r["styles"]["dimension"]["decimal_separator"], json!(","));
    // undo takes the set back: the second drawing is ISO again
    b.ok("session.undo", json!({}));
    let list = b.ok(
        "drawing.standard_list",
        json!({"doc": d2, "folder": styles}),
    );
    assert_eq!(list["drawing"]["standard"], json!("ISO"));
    // and the set can be deleted
    b.ok(
        "drawing.style_delete",
        json!({"name": "Workshop", "folder": styles}),
    );
    let list = b.ok("drawing.standard_list", json!({"folder": styles}));
    assert!(list["style_sets"].as_array().unwrap().is_empty());
    // DIN is a standard drawing.new knows too
    let r = b.ok("drawing.new", json!({"standard": "DIN"}));
    assert_eq!(r["angle"], json!("first"));
}

#[test]
fn a_sheet_saved_as_a_template_starts_a_new_drawing_with_its_title_block_and_properties() {
    let mut b = Bench::new("templates");
    let tpl = b.folder("templates");
    // a part with properties of its own
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": 5}),
    );
    b.ok(
        "part.property_set",
        json!({"key": "PartNumber", "value": "BR-7"}),
    );
    b.ok(
        "part.property_set",
        json!({"key": "Finish", "value": "Anodised"}),
    );
    b.ok(
        "document.save",
        json!({"path": "bracket.sforge", "overwrite": true}),
    );

    let doc = b.ok(
        "drawing.new",
        json!({"title": "Bracket", "size": "A4", "orientation": "portrait"}),
    )["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    b.ok(
        "drawing.set_properties",
        json!({"company": "Valhalla Works", "author": "Tux"}),
    );
    b.ok("drawing.set_standard", json!({"standard": "DIN"}));
    b.ok("drawing.add_view", json!({"kind": "base", "file": "bracket.sforge", "orientation": "front", "scale": 1, "at": [100, 150]}));
    // an own title block: empty, two lines, a field bound to the model's own property
    let r = b.ok(
        "drawing.title_block_set",
        json!({"name": "Workshop", "from": "empty", "width": 120, "height": 30,
               "add_line": [0, 15, 120, 15], "use_on": 1}),
    );
    assert_eq!(r["made"], json!(true));
    // the outline moved with the new size: lines at x = 120 and y = 30, and the added one
    let lines = r["title_block"]["lines"].as_array().unwrap().clone();
    assert_eq!(lines.len(), 5);
    assert!(
        lines.contains(&json!([120.0, 0.0, 120.0, 30.0])),
        "{lines:?}"
    );
    assert!(
        lines.contains(&json!([0.0, 30.0, 120.0, 30.0])),
        "{lines:?}"
    );
    b.ok(
        "drawing.title_block_field",
        json!({"block": "Workshop", "field": "finish", "kind": "property", "text": "Model.Finish", "x": 4, "y": 4}),
    );
    b.ok(
        "drawing.title_block_field",
        json!({"block": "Workshop", "field": "part", "kind": "property", "text": "Model.PartNumber", "x": 4, "y": 19, "height": 5, "bold": true}),
    );
    b.ok(
        "drawing.title_block_field",
        json!({"block": "Workshop", "field": "label", "kind": "static", "text": "FINISH", "x": 60, "y": 4}),
    );
    assert!(
        b.err(
            "drawing.title_block_field",
            json!({"block": "Workshop", "field": "x", "kind": "property", "text": "Nothing.Here"})
        )
        .contains("property")
    );
    assert!(
        b.err(
            "drawing.title_block_field",
            json!({"block": "Nope", "field": "x"})
        )
        .contains("title_block_set")
    );
    let words = b.texts(&doc);
    assert!(words.contains(&"Anodised".to_owned()), "{words:?}");
    assert!(words.contains(&"BR-7".to_owned()), "{words:?}");
    assert!(words.contains(&"FINISH".to_owned()), "{words:?}");
    // the keys a field can ask for include the model's own property
    let list = b.ok("drawing.standard_list", json!({}));
    let keys = list["drawing"]["keys"].as_array().unwrap();
    assert!(keys.contains(&json!("Model.Finish")), "{keys:?}");
    assert_eq!(list["drawing"]["values"]["Model.Finish"], json!("Anodised"));
    // a field taken out is gone
    b.ok(
        "drawing.title_block_field",
        json!({"block": "Workshop", "field": "label", "remove": true}),
    );
    assert!(!b.texts(&doc).contains(&"FINISH".to_owned()));

    // the sheet as a template
    let r = b.ok(
        "drawing.template_save",
        json!({"name": "A4 workshop", "folder": tpl}),
    );
    assert_eq!(r["size"], json!("A4"));
    assert_eq!(r["title_block"], json!(2));
    let list = b.ok("drawing.template_list", json!({"folder": tpl}));
    let t = &list["templates"][0];
    assert_eq!(t["name"], json!("A4 workshop"));
    assert_eq!(t["orientation"], json!("portrait"));
    assert_eq!(t["standard"], json!("DIN"));
    assert_eq!(t["properties"]["Company"], json!("Valhalla Works"));

    // a new drawing from it: the paper, the block, the standard and the company come along
    let r = b.ok(
        "drawing.new_from_template",
        json!({"template": "A4 workshop", "title": "Next", "folder": tpl}),
    );
    let doc2 = r["doc"].as_str().unwrap().to_owned();
    assert_ne!(doc2, doc);
    assert_eq!(r["angle"], json!("first"));
    let sheet = &r["sheets"][0];
    assert_eq!(sheet["size"], json!("A4"));
    assert_eq!(sheet["orientation"], json!("portrait"));
    // portrait A4 is 210 wide and 297 high
    assert_eq!(
        (sheet["width"].as_f64(), sheet["height"].as_f64()),
        (Some(210.0), Some(297.0))
    );
    assert_eq!(sheet["title_block"], json!("A4 workshop"));
    let list = b.ok("drawing.standard_list", json!({"doc": doc2}));
    assert_eq!(list["drawing"]["standard"], json!("DIN"));
    let block = &list["drawing"]["title_blocks"]["A4 workshop"];
    assert_eq!(block["width"], json!(120.0));
    assert_eq!(block["fields"].as_array().unwrap().len(), 2);
    let info = b.ok("drawing.info", json!({"doc": doc2}));
    assert_eq!(info["properties"]["Company"], json!("Valhalla Works"));
    assert_eq!(info["properties"]["Title"], json!("Next"));
    // with a view of the part, the template's field shows its property in the new drawing
    b.ok("drawing.add_view", json!({"doc": doc2, "kind": "base", "file": "bracket.sforge", "orientation": "front", "scale": 1, "at": [100, 150]}));
    assert!(b.texts(&doc2).contains(&"Anodised".to_owned()));

    // put on a sheet of a drawing of its own, the template's paper replaces the sheet's
    let doc3 = b.ok("drawing.new", json!({"size": "A2"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = b.ok(
        "drawing.template_apply",
        json!({"doc": doc3, "name": "A4 workshop", "styles": false, "folder": tpl}),
    );
    assert_eq!(r["sheets"][0]["size"], json!("A4"));
    assert_eq!(r["standard"], json!("ISO"));
    assert!(
        b.err(
            "drawing.template_apply",
            json!({"doc": doc3, "name": "Nope", "folder": tpl})
        )
        .contains("A4 workshop")
    );
    // and deleted
    b.ok(
        "drawing.template_delete",
        json!({"name": "A4 workshop", "folder": tpl}),
    );
    assert!(
        b.ok("drawing.template_list", json!({"folder": tpl}))["templates"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_style_or_template_file_of_another_kind_or_a_newer_version_is_listed_apart() {
    let mut b = Bench::new("files");
    let dir = b.dir.join("tpl");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.npcdwt"),
        "{\"format\": \"norse-paracad-drawing-template\", \"version\": 2, \"name\": \"x\"}",
    )
    .unwrap();
    std::fs::write(dir.join("b.npcdwt"), "not json").unwrap();
    std::fs::write(dir.join("c.npcdwt"), "{\"format\": \"norse-paracad-drawing-template\", \"version\": 1, \"name\": \"Old\", \"standard\": \"ISO\", \"sheet\": {\"size\": \"A4\"}}").unwrap();
    let r = b.ok(
        "drawing.template_list",
        json!({"folder": dir.display().to_string()}),
    );
    let names: Vec<&str> = r["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Old"]);
    let bad = r["unreadable"].as_array().unwrap();
    assert_eq!(bad.len(), 2);
    assert!(bad[0].as_str().unwrap().contains("version 2"), "{bad:?}");
}

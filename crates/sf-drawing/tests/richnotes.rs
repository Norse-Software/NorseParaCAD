#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Formatted notes with leaders, and general tables: text widths and cell places checked against
//! numbers worked out here from the font file's own advance widths (read with a font tool, not
//! with this program: Liberation Sans has 2048 units to the em, capitals 1409 units tall, so a text
//! of `U` units of advance in capitals `h` millimetres tall is `U * h / 1409` wide) and from the
//! rules the commands state.
//!
//! The plate lies with its lower left corner at the origin; seen from the top at scale 1 and put
//! at (200, 150) on the sheet it fills x 170..230, y 130..170, so a point `[u, v]` of the view is
//! the sheet's (200 + u, 150 + v), and a hole at (x, y) on the plate is at (x - 30, y - 20) in the
//! view.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::richnote::fill_fields;
use sf_drawing::richtext::{self, SLANT};
use sf_drawing::{Item, Scene, Table};

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-markup-{}-{tag}", std::process::id()));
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

    /// What a command that fails says: the message and the hint.
    fn err(&mut self, name: &str, args: Value) -> String {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        format!(
            "{} {}",
            v["error"]["message"].as_str().unwrap_or(""),
            v["error"]["hint"].as_str().unwrap_or("")
        )
    }

    /// The plate with its holes `(x, y, diameter)`, one hole feature each, saved as plate.sforge.
    fn plate(&mut self, holes: &[(f64, f64, f64)]) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
        );
        for (x, y, d) in holes {
            self.hole(*x, *y, json!({"diameter": d}));
        }
        self.save_plate();
    }

    fn hole(&mut self, x: f64, y: f64, fields: Value) {
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [x, y], "radius": 1.0}),
        );
        let mut args = fields;
        args["sketch_id"] = sk;
        self.ok("feature.add_hole", args);
    }

    fn save_plate(&mut self) {
        self.ok(
            "document.save",
            json!({"path": "plate.sforge", "overwrite": true}),
        );
    }

    /// A drawing with the plate seen from the top, at a scale, at (200, 150). Gives the view's id.
    fn top_view(&mut self, scale: f64) -> i64 {
        self.view_from("top", scale)
    }

    fn view_from(&mut self, orientation: &str, scale: f64) -> i64 {
        self.ok("drawing.new", json!({"title": "Plate"}));
        self.ok(
            "drawing.add_view",
            json!({"kind": "base", "file": "plate.sforge", "orientation": orientation,
                   "scale": scale, "at": [200, 150]}),
        )["view"]
            .as_i64()
            .unwrap()
    }

    /// The plate with four holes of 6.6 at (10, 10), (50, 10), (10, 30) and (50, 30), as a drawing.
    fn four_holes(&mut self, tag: &str) -> i64 {
        let _ = tag;
        self.plate(&[
            (10.0, 10.0, 6.6),
            (50.0, 10.0, 6.6),
            (10.0, 30.0, 6.6),
            (50.0, 30.0, 6.6),
        ]);
        self.top_view(1.0)
    }

    fn scene(&mut self) -> Scene {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }

    /// Everything the sheet says about the drawing: the annotations and tables as `drawing.info`
    /// lists them.
    fn info(&mut self) -> Value {
        self.ok("drawing.info", json!({}))["sheets"][0].clone()
    }

    fn notes(&mut self) -> Vec<Value> {
        self.info()["annotations"].as_array().unwrap().clone()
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

/// The width of a text of `units` of advance in capitals `h` tall.
fn wide(units: f64, h: f64) -> f64 {
    units * h / 1409.0
}

// ------------------------------------------------------------------ the layout of text

#[test]
fn digits_are_as_wide_as_the_font_says() {
    // two eights, 1139 units each, capitals 3.5 mm
    let set = richtext::layout("88", 3.5);
    assert!(near(set.width, wide(2.0 * 1139.0, 3.5)), "{}", set.width);
    assert_eq!(set.pieces.len(), 1);
    assert!(near(set.pieces[0].height, 3.5));
}

#[test]
fn bold_runs_follow_each_other_on_the_baseline() {
    // bold A is 1479 units, regular A 1366
    let set = richtext::layout("<b>A</b>A", 3.0);
    assert_eq!(set.pieces.len(), 2);
    assert!(set.pieces[0].bold && !set.pieces[1].bold);
    assert!(near(set.pieces[1].x, wide(1479.0, 3.0)));
    assert!(near(set.width, wide(1479.0 + 1366.0, 3.0)));
}

#[test]
fn symbol_escapes_are_the_diameter_degree_and_plus_minus_signs() {
    // the diameter sign stands in as O with a slash (1593 units), degree 819, plus-minus 1124
    let set = richtext::layout("%%c%%d%%p%%%", 3.0);
    assert_eq!(set.pieces[0].text, "\u{2300}\u{b0}\u{b1}%");
    // a percent sign is 1821 units in this font
    assert!(
        near(set.width, wide(1593.0 + 819.0 + 1124.0 + 1821.0, 3.0)),
        "{}",
        set.width
    );
}

#[test]
fn superscript_and_subscript_are_smaller_and_shifted() {
    let h = 3.5;
    let set = richtext::layout("8<sup>8</sup><sub>8</sub>", h);
    assert_eq!(set.pieces.len(), 3);
    let (sup, sub) = (&set.pieces[1], &set.pieces[2]);
    // 0.7 of the size, raised 0.6 of it; lowered 0.25 of it
    assert!(near(sup.height, 0.7 * h) && near(sub.height, 0.7 * h));
    assert!(near(sup.y, 0.6 * h), "{}", sup.y);
    assert!(near(sub.y, -0.25 * h), "{}", sub.y);
    assert!(near(sup.x, wide(1139.0, h)));
    assert!(near(sub.x, wide(1139.0, h) + wide(1139.0, 0.7 * h)));
}

#[test]
fn a_stacked_fraction_has_a_bar_between_numerator_and_denominator() {
    let h = 3.0;
    let set = richtext::layout("<frac>1/8</frac>", h);
    // halves 2.1 tall; bar 1.5 over the baseline; halves 0.6 clear of it
    let (n, d) = (&set.pieces[0], &set.pieces[1]);
    assert_eq!((n.text.as_str(), d.text.as_str()), ("1", "8"));
    assert!(near(n.height, 2.1) && near(d.height, 2.1));
    assert!(near(n.y, 1.5 + 0.6), "{}", n.y);
    assert!(near(d.y, 1.5 - 0.6 - 2.1), "{}", d.y);
    let inner = wide(1139.0, 2.1);
    // 0.2 of the size to keep clear of its neighbours, half on each side
    assert!(near(set.width, inner + 0.6), "{}", set.width);
    assert_eq!(set.rules.len(), 1);
    let bar = set.rules[0];
    assert!(near(bar.x0, 0.3) && near(bar.x1, 0.3 + inner) && near(bar.y, 1.5));
    // the numerator is as wide as the denominator here, so both start at the bar's end
    assert!(near(n.x, 0.3) && near(d.x, 0.3));
}

#[test]
fn a_narrower_half_is_centred_on_the_bar() {
    // "1" is 1139 units; "/" is 569
    let set = richtext::layout("<frac>/8</frac>", 3.0);
    let (n, d) = (&set.pieces[0], &set.pieces[1]);
    assert_eq!(n.text, "");
    let inner = wide(1139.0, 2.1);
    assert!(near(d.x, 0.3));
    assert!(near(n.x, 0.3 + inner / 2.0), "{}", n.x);
}

#[test]
fn underline_hangs_a_fifth_under_the_baseline() {
    let set = richtext::layout("<u>88</u>8", 3.0);
    assert_eq!(set.rules.len(), 1);
    let r = set.rules[0];
    assert!(near(r.x0, 0.0) && near(r.x1, wide(2.0 * 1139.0, 3.0)));
    assert!(near(r.y, -0.15 * 3.0));
}

#[test]
fn lines_stand_one_and_a_half_heights_apart() {
    let set = richtext::layout("8\n8\\n8", 3.0);
    assert_eq!(set.baselines.len(), 3);
    assert!(near(set.baselines[1], -4.5) && near(set.baselines[2], -9.0));
    // the second line starts at the left again
    assert!(near(set.pieces[1].x, 0.0));
}

#[test]
fn a_line_with_a_larger_size_pushes_itself_further_down() {
    let set = richtext::layout("8\n<size=5>8</size>", 3.0);
    assert!(near(set.baselines[1], -7.5), "{}", set.baselines[1]);
    assert!(near(set.pieces[1].height, 5.0));
    assert!(near(set.width, wide(1139.0, 5.0)));
}

#[test]
fn escaped_and_unknown_tags_are_written_as_they_are() {
    let set = richtext::layout("\\<b>8 <x> 1 < 2", 3.0);
    assert_eq!(set.pieces.len(), 1);
    assert_eq!(set.pieces[0].text, "<b>8 <x> 1 < 2");
    assert!(!set.pieces[0].bold);
    // an unmatched closing tag is text too
    assert_eq!(richtext::layout("8</b>", 3.0).pieces[0].text, "8</b>");
}

#[test]
fn italic_letters_lean_twelve_degrees_about_the_baseline() {
    let set = richtext::layout("<i>H</i>", 3.5);
    let loops = richtext::italic_loops(&set.pieces[0]);
    assert!(!loops.is_empty());
    let pts: Vec<(f64, f64)> = loops.concat();
    let max_x = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let min_x = pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let (max_y, min_y) = (
        pts.iter().map(|p| p.1).fold(f64::MIN, f64::max),
        pts.iter().map(|p| p.1).fold(f64::MAX, f64::min),
    );
    // H spans x 168..1312 and y 0..1409 in the font: its top right corner leans right by
    // tan(12 degrees) times the capital height, its bottom left corner does not move
    assert!(near(SLANT, 12.0_f64.to_radians().tan()));
    assert!(near(min_y, 0.0) && near(max_y, 3.5));
    assert!(
        near(max_x, wide(1312.0, 3.5) + 12.0_f64.to_radians().tan() * 3.5),
        "{max_x}"
    );
    assert!(near(min_x, wide(168.0, 3.5)), "{min_x}");
}

#[test]
fn fields_are_filled_in_by_name() {
    let mut v = indexmap::IndexMap::new();
    v.insert("Model.Material".to_owned(), "Steel S235".to_owned());
    v.insert("Drawing.Title".to_owned(), "Plate <1>".to_owned());
    assert_eq!(
        fill_fields("Mat: {Material}, {Title}, {Nope}, {open", &v),
        "Mat: Steel S235, Plate \\<1>, {Nope}, {open"
    );
    // a value is never read as markup
    let set = richtext::layout(&fill_fields("{Title}", &v), 3.0);
    assert_eq!(set.pieces[0].text, "Plate <1>");
}

#[test]
fn csv_cells_may_hold_separators_quotes_and_line_breaks() {
    use sf_drawing::tables::{detect_delimiter, parse_csv};
    let text = "A;B\r\n\"x;y\";\"say \"\"hi\"\"\"\n\n\"two\nlines\";\n";
    assert_eq!(detect_delimiter(text), ';');
    assert_eq!(
        parse_csv(text, ';'),
        vec![
            vec!["A", "B"],
            vec!["x;y", "say \"hi\""],
            vec!["two\nlines", ""]
        ]
    );
    assert_eq!(detect_delimiter("a\tb\tc,d"), '\t');
    assert_eq!(detect_delimiter("abc"), ',');
}

#[test]
fn a_cell_is_where_the_rows_and_widths_put_it() {
    let mut t = Table::new("custom");
    t.columns = vec!["A".into(), "B".into(), "C".into()];
    t.widths = vec![40.0, 20.0, 10.0];
    t.rows = vec![vec!["1".into(); 3], vec!["2".into(); 3]];
    t.row_height = 7.0;
    t.heading = true;
    (t.x, t.y, t.corner) = (20.0, 30.0, "bottom-left".into());
    // 3 lines of 7: 20..90 wide 70, 30..51 tall
    assert_eq!(t.cell_rect(None, 1), Some((60.0, 44.0, 80.0, 51.0)));
    assert_eq!(t.cell_rect(Some(0), 2), Some((80.0, 37.0, 90.0, 44.0)));
    assert_eq!(t.cell_rect(Some(1), 0), Some((20.0, 30.0, 60.0, 37.0)));
    assert_eq!(t.cell_rect(Some(2), 0), None);
    assert_eq!(t.cell_rect(Some(0), 3), None);
    // a title takes the top row; no heading moves the rows up; a right-hand corner moves it left
    t.title = "T".into();
    assert_eq!(t.title_rect(), Some((20.0, 51.0, 90.0, 58.0)));
    assert_eq!(t.cell_rect(None, 0), Some((20.0, 44.0, 60.0, 51.0)));
    t.heading = false;
    assert_eq!(t.cell_rect(None, 0), None);
    // (one line less: 3 lines of 7, 30..51, the title 44..51, the first row under it)
    assert_eq!(t.cell_rect(Some(0), 0), Some((20.0, 37.0, 60.0, 44.0)));
    t.corner = "bottom-right".into();
    assert_eq!(t.cell_rect(Some(1), 0), Some((-50.0, 30.0, -10.0, 37.0)));
}

// ------------------------------------------------------------------ the commands

fn paths(scene: &Scene) -> Vec<Vec<(f64, f64)>> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path { points, .. } => Some(points.clone()),
            _ => None,
        })
        .collect()
}

fn texts(scene: &Scene) -> Vec<(String, (f64, f64), f64)> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text {
                text, at, height, ..
            } => Some((text.clone(), *at, *height)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_note_with_a_bent_leader_and_an_arrow_is_drawn_where_the_points_say() {
    let mut b = Bench::new("leader");
    let view = b.four_holes("leader");
    let r = b.ok(
        "drawing.add_formatted_note",
        json!({"view": view, "at": [10, 5], "offset": [20, 15], "text": "%%c12 <sup>+0.1</sup>",
               "leader": {"end": "arrow", "path": [[10, 15]]}}),
    );
    // "Ø12 " at 3.5 mm (1593 + 2 x 1139 + 569 units), then "+0.1" at 0.7 of that
    // (1196 + 1139 + 569 + 1139 units)
    let want =
        wide(1593.0 + 2.0 * 1139.0 + 569.0, 3.5) + wide(1196.0 + 1139.0 + 569.0 + 1139.0, 2.45);
    assert!(
        near(r["width"].as_f64().unwrap(), want),
        "{} {want}",
        r["width"]
    );
    let scene = b.scene();
    // tip (210, 155), bend (210, 165), text from (230, 170)
    let line = paths(&scene)
        .into_iter()
        .find(|p| p.len() == 3)
        .expect("the leader is a path of three points");
    assert!(near(line[0].0, 210.0) && near(line[0].1, 155.0));
    assert!(near(line[1].0, 210.0) && near(line[1].1, 165.0));
    assert!(near(line[2].0, 230.0) && near(line[2].1, 170.0));
    // the arrow head: 3 mm style size times 1.4 = 4.2 long, pointing down the leader
    let head = scene.items.iter().find_map(|i| match i {
        Item::Polygon { points, .. }
            if points.len() == 3 && near(points[0].0, 210.0) && near(points[0].1, 155.0) =>
        {
            Some(points.clone())
        }
        _ => None,
    });
    let head = head.expect("an arrow head at the tip");
    assert!(near(head[1].1, 159.2) && near(head[2].1, 159.2));
    assert!(near(head[1].0 - 210.0, 1.344) && near(head[2].0 - 210.0, -1.344));
    // the words: first baseline 1.2 over the seat, the raised part 0.6 of its size higher
    let said = texts(&scene);
    let main = said
        .iter()
        .find(|t| t.0.starts_with('\u{2300}'))
        .expect("the words");
    assert_eq!(main.0, "\u{2300}12 ");
    assert!(near(main.1.0, 230.0) && near(main.1.1, 171.2));
    let sup = said.iter().find(|t| t.0 == "+0.1").expect("the tolerance");
    assert!(near(sup.2, 0.7 * 3.5));
    assert!(near(sup.1.1, 171.2 + 0.6 * 3.5), "{}", sup.1.1);
    assert!(near(
        sup.1.0,
        230.0 + wide(1593.0 + 2.0 * 1139.0 + 569.0, 3.5)
    ));
}

#[test]
fn a_dot_leader_ends_in_a_filled_circle_and_none_in_nothing() {
    let mut b = Bench::new("dot");
    let view = b.four_holes("dot");
    b.ok(
        "drawing.add_formatted_note",
        json!({"view": view, "at": [0, 0], "text": "x", "leader": {"end": "dot"}}),
    );
    let scene = b.scene();
    let dot = scene.items.iter().find_map(|i| match i {
        Item::Ellipse {
            centre, rx, brush, ..
        } if brush.is_some() && near(centre.0, 200.0) => Some((*centre, *rx)),
        _ => None,
    });
    let (c, rx) = dot.expect("a dot at the tip");
    assert!(near(c.1, 150.0));
    // 0.3 of the 4.2 mm arrow size
    assert!(near(rx, 1.26), "{rx}");
    let n = b.notes().len();
    let id = b.notes()[n - 1]["id"].as_i64().unwrap();
    b.ok(
        "drawing.set_formatted_note",
        json!({"annotation": id, "leader": {"end": "none"}}),
    );
    let scene = b.scene();
    assert!(!scene.items.iter().any(|i| matches!(i, Item::Ellipse { brush: Some(_), centre, .. } if near(centre.0, 200.0) && near(centre.1, 150.0))));
    // the line is still there: tip (200,150) to the text (200, 158)
    assert!(scene.items.iter().any(|i| matches!(i, Item::Line { a, b, .. } if near(a.0, 200.0) && near(a.1, 150.0) && near(b.0, 200.0) && near(b.1, 158.0))));
    // taking the leader off leaves a note
    b.ok(
        "drawing.set_formatted_note",
        json!({"annotation": id, "remove_leader": true}),
    );
    let scene = b.scene();
    assert!(!scene.items.iter().any(|i| matches!(i, Item::Line { a, b, .. } if near(a.0, 200.0) && near(a.1, 150.0) && near(b.0, 200.0) && near(b.1, 158.0))));
    assert_eq!(b.notes().last().unwrap()["kind"], json!("note"));
}

#[test]
fn fields_in_a_note_follow_the_drawing() {
    let mut b = Bench::new("fields");
    let view = b.four_holes("fields");
    b.ok(
        "drawing.add_formatted_note",
        json!({"view": view, "at": [0, 0], "text": "{Drawing.Title} / {Sheet.Scale} / {Missing}"}),
    );
    let said = texts(&b.scene());
    assert!(
        said.iter().any(|t| t.0 == "Plate / 1:1 / {Missing}"),
        "{said:?}"
    );
    b.ok("drawing.set_properties", json!({"title": "Lid"}));
    let said = texts(&b.scene());
    assert!(
        said.iter().any(|t| t.0 == "Lid / 1:1 / {Missing}"),
        "{said:?}"
    );
}

#[test]
fn plain_notes_are_left_alone_and_bad_input_is_refused() {
    let mut b = Bench::new("plain");
    let view = b.four_holes("plain");
    b.ok(
        "drawing.add_note",
        json!({"view": view, "kind": "note", "at": [0, 0], "text": "<b>{Title}</b> 1 < 2"}),
    );
    let said = texts(&b.scene());
    assert!(said.iter().any(|t| t.0 == "<b>{Title}</b> 1 < 2"));
    assert!(
        b.err(
            "drawing.add_formatted_note",
            json!({"view": view, "at": [0, 0], "text": "  "})
        )
        .contains("needs `text`")
    );
    assert!(
        b.err(
            "drawing.add_formatted_note",
            json!({"view": view, "at": [0, 0], "text": "x", "leader": {"end": "star"}})
        )
        .contains("arrow")
    );
    assert!(
        b.err(
            "drawing.add_formatted_note",
            json!({"view": view, "at": [0, 0], "text": "x", "text_height": -1})
        )
        .contains("above zero")
    );
}

#[test]
fn measuring_text_gives_the_layout() {
    let mut b = Bench::new("measure");
    let r = b.ok(
        "drawing.measure_text",
        json!({"text": "88\n<u>8</u>", "text_height": 3.5}),
    );
    assert!(near(r["width"].as_f64().unwrap(), wide(2.0 * 1139.0, 3.5)));
    assert_eq!(r["lines"], json!(2));
    assert_eq!(r["rules"].as_array().unwrap().len(), 1);
}

#[test]
fn a_csv_becomes_a_table_with_cells_where_the_widths_put_them() {
    let mut b = Bench::new("csv");
    b.four_holes("csv");
    let r = b.ok(
        "drawing.import_table_csv",
        json!({"csv": "Name,Qty\n\"Bolt, M6\",4\n\"say \"\"hi\"\"\",2\n", "at": [20, 30],
               "corner": "bottom-left", "widths": [40, 20]}),
    );
    let t = &r["custom"];
    assert_eq!(t["columns"], json!(["Name", "Qty"]));
    assert_eq!(t["rows"], json!([["Bolt, M6", "4"], ["say \"hi\"", "2"]]));
    let said = texts(&b.scene());
    // 3 lines of 7: the first row spans y 37..44; its text sits (7 - 3) / 2 + 0.15 * 3 over its
    // bottom, 1.6 in from the left of its column
    let bolt = said.iter().find(|t| t.0 == "Bolt, M6").expect("the cell");
    assert!(
        near(bolt.1.0, 21.6) && near(bolt.1.1, 37.0 + 2.0 + 0.45),
        "{:?}",
        bolt.1
    );
    let qty = said.iter().find(|t| t.0 == "4").expect("the cell");
    assert!(near(qty.1.0, 20.0 + 40.0 + 1.6));
    // the headings are one row higher
    let name = said.iter().find(|t| t.0 == "Name").expect("the heading");
    assert!(near(name.1.1, 44.0 + 2.0 + 0.45));
}

#[test]
fn a_csv_without_headings_and_with_semicolons_and_ragged_rows() {
    let mut b = Bench::new("csv2");
    b.four_holes("csv2");
    let r = b.ok(
        "drawing.import_table_csv",
        json!({"csv": "1;2;3\n4;5\n", "header": false, "title": "T"}),
    );
    let t = &r["custom"];
    assert_eq!(t["columns"], json!(["Column 1", "Column 2", "Column 3"]));
    assert_eq!(t["rows"], json!([["1", "2", "3"], ["4", "5", ""]]));
    assert_eq!(t["heading"], json!(false));
    assert!(
        b.err("drawing.import_table_csv", json!({"csv": "", }))
            .contains("no rows")
    );
    assert!(
        b.err(
            "drawing.import_table_csv",
            json!({"csv": "a", "path": "x.csv"})
        )
        .contains("either")
    );
}

#[test]
fn a_csv_file_in_the_project_is_read() {
    let mut b = Bench::new("csv3");
    b.four_holes("csv3");
    std::fs::write(b.dir.join("parts.csv"), "A,B\n1,2\n").unwrap();
    let r = b.ok("drawing.import_table_csv", json!({"path": "parts.csv"}));
    assert_eq!(r["custom"]["rows"], json!([["1", "2"]]));
}

#[test]
fn cells_rows_columns_and_options_change_the_table() {
    let mut b = Bench::new("edit");
    b.four_holes("edit");
    let r = b.ok(
        "drawing.add_custom_table",
        json!({"columns": ["A", "B"], "rows": [["1", "2"]], "at": [20, 30], "corner": "bottom-left",
               "widths": [30, 30]}),
    );
    let id = r["table"].as_i64().unwrap();
    b.ok(
        "drawing.set_table_cell",
        json!({"table": id, "row": 0, "column": 1, "text": "two"}),
    );
    b.ok(
        "drawing.set_table_cell",
        json!({"table": id, "column": 0, "text": "Alpha"}),
    );
    let r = b.ok(
        "drawing.table_edit",
        json!({"table": id, "op": "add_row", "cells": ["3", "4"]}),
    );
    assert_eq!(r["table"]["rows"], json!([["1", "two"], ["3", "4"]]));
    assert_eq!(r["table"]["columns"][0], json!("Alpha"));
    let r = b.ok(
        "drawing.table_edit",
        json!({"table": id, "op": "add_column", "name": "C", "cells": ["x", "y"], "width": 15, "index": 1}),
    );
    assert_eq!(r["table"]["columns"], json!(["Alpha", "C", "B"]));
    assert_eq!(r["table"]["widths"], json!([30.0, 15.0, 30.0]));
    assert_eq!(
        r["table"]["rows"],
        json!([["1", "x", "two"], ["3", "y", "4"]])
    );
    let r = b.ok(
        "drawing.table_edit",
        json!({"table": id, "op": "remove_column", "index": 0}),
    );
    assert_eq!(r["table"]["widths"], json!([15.0, 30.0]));
    let r = b.ok(
        "drawing.table_edit",
        json!({"table": id, "op": "remove_row", "index": 0}),
    );
    assert_eq!(r["table"]["rows"], json!([["y", "4"]]));
    let r = b.ok(
        "drawing.set_table_options",
        json!({"table": id, "heading": false, "row_height": 10, "widths": [20, 25]}),
    );
    assert_eq!(r["table"]["widths"], json!([20.0, 25.0]));
    // one row and no heading: 10 tall, the cell at y 30..40
    let said = texts(&b.scene());
    let cell = said.iter().find(|t| t.0 == "y").expect("the cell");
    assert!(
        near(cell.1.0, 21.6) && near(cell.1.1, 30.0 + 3.5 + 0.45),
        "{:?}",
        cell.1
    );
    assert!(!said.iter().any(|t| t.0 == "C"), "the heading is off");
    assert!(
        b.err(
            "drawing.set_table_cell",
            json!({"table": id, "row": 5, "column": 0, "text": "x"})
        )
        .contains("rows")
    );
    assert!(
        b.err(
            "drawing.table_edit",
            json!({"table": id, "op": "remove_row"})
        )
        .contains("index")
    );
}

#[test]
fn the_files_still_come_out_with_formatted_notes_and_tables_in_them() {
    let mut b = Bench::new("export");
    let view = b.four_holes("export");
    b.ok(
        "drawing.add_formatted_note",
        json!({"view": view, "at": [0, 0], "offset": [5, 5],
               "text": "<b>Bold</b> <i>lean</i> <u>under</u> <frac>1/2</frac> H<sub>2</sub>O",
               "leader": {"end": "arrow", "path": [[0, 5]]}}),
    );
    b.ok(
        "drawing.add_formatted_note",
        json!({"view": view, "at": [0, 0], "offset": [5, -9], "text": "T:{Drawing.Title}"}),
    );
    b.ok(
        "drawing.import_table_csv",
        json!({"csv": "Name,Qty\nBolt,4\n"}),
    );
    let svg = b.svg("n.svg");
    assert!(svg.contains("Bold") && svg.contains("Bolt"));
    b.ok(
        "drawing.export_pdf",
        json!({"path": "n.pdf", "overwrite": true}),
    );
    assert!(std::fs::metadata(b.dir.join("n.pdf")).unwrap().len() > 500);
    b.ok(
        "drawing.export_dxf",
        json!({"path": "n.dxf", "overwrite": true}),
    );
    let dxf = std::fs::read_to_string(b.dir.join("n.dxf")).unwrap();
    assert!(dxf.contains("Bold") && dxf.contains("Bolt"));
    // the field is filled in there too, and no tag is left in any of the words
    assert!(dxf.lines().any(|l| l.trim() == "T:Plate"));
    assert!(!dxf.contains("<b>") && !dxf.contains("<sub>"));
    // the leaning word is a word in the DXF (a picture of letters would not be searchable) ...
    assert!(
        dxf.lines().any(|l| l.trim() == "lean"),
        "no TEXT with the word in the DXF"
    );
    // ... and outlines in the other files
    let scene = b.scene();
    assert!(
        scene
            .items
            .iter()
            .any(|i| matches!(i, Item::FillPath { .. }))
    );
    assert!(!texts(&scene).iter().any(|t| t.0 == "lean"));
}

#[test]
fn a_formatted_note_is_saved_undone_and_reloaded() {
    let mut b = Bench::new("save");
    let view = b.four_holes("save");
    b.ok(
        "drawing.add_formatted_note",
        json!({"view": view, "at": [0, 0], "text": "<b>x</b>", "leader": {"end": "dot", "path": [[1, 2]]}}),
    );
    let first = texts(&b.scene());
    // undo takes the note off, redo brings it back with its words, leader and format
    b.ok("session.undo", json!({}));
    assert!(!texts(&b.scene()).iter().any(|t| t.0 == "x"));
    b.ok("session.redo", json!({}));
    assert_eq!(texts(&b.scene()), first);
    let doc = b.s.active().unwrap().to_owned();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "note-drawing", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    assert_eq!(texts(&b.scene()), first);
    assert!(
        b.scene()
            .items
            .iter()
            .any(|i| matches!(i, Item::Ellipse { brush: Some(_), .. }))
    );
}

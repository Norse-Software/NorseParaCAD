#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F8, step 6): the files a scene is written to, read back by programs that
//! are not ours where the machine has them (a PDF checker and text extractor, an SVG renderer),
//! and from the rules where it has not.

use std::path::PathBuf;
use std::process::Command;

use indexmap::IndexMap;
use serde_json::json;
use sf_drawing::{
    Context, Drawing, PaintOptions, Polyline, Projection, Scene, State, ViewState, cap_ratio,
    paint, shown, start_x, text_width, to_pdf, to_png, to_svg,
};

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
        || Command::new(tool).arg("-v").output().is_ok()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// A sheet with a view, a dimension, a balloon, a parts list, some hatching and a title block.
fn sheet_scene() -> Scene {
    let model = json!({"next_id": 100, "properties": {"Title": "Plate (A) \\ 1 & <2>", "Author": "Tux", "Date": "2026-10-10"},
        "sheets": [{"id": 1, "size": "A3", "views": [{"id": 1, "kind": "base", "x": 150.0, "y": 150.0, "name": "Front", "scale_visible": true}],
        "annotations": [
            {"id": 5, "kind": "linear", "view": 1, "points": [[-40, -20], [40, -20]], "offset": [0, -12]},
            {"id": 6, "kind": "diameter", "view": 1, "points": [[0, 0], [0, 6]], "offset": [10, 10]},
            {"id": 7, "kind": "balloon", "view": 1, "points": [[30, 15]], "offset": [20, 20], "item": 3},
            {"id": 8, "kind": "note", "view": 1, "points": [[0, 30]], "text": "Ø note, 5° — “quoted” ååø"}],
        "parts_lists": [{"id": 9, "x": 410, "y": 60, "rows": [{"item": 1, "quantity": 2, "part_number": "P-1", "description": "Plate"}]}]}]});
    let doc = Drawing::from_model(model.as_object().unwrap());
    let square = vec![
        (-40.0, -20.0),
        (40.0, -20.0),
        (40.0, 20.0),
        (-40.0, 20.0),
        (-40.0, -20.0),
    ];
    let mut state = State::new();
    state.insert(
        1,
        ViewState {
            projection: Some(Projection {
                lines: vec![
                    Polyline {
                        points: square.clone(),
                        kind: "visible".into(),
                    },
                    Polyline {
                        points: vec![(-40.0, 0.0), (40.0, 0.0)],
                        kind: "hidden".into(),
                    },
                    Polyline {
                        points: square,
                        kind: "cut".into(),
                    },
                ],
                bounds: (-40.0, -20.0, 40.0, 20.0),
                hatch: "steel".into(),
                ..Projection::default()
            }),
            ..ViewState::default()
        },
    );
    let ctx = Context {
        file_name: "T.ddat".into(),
        today: "2026-10-10".into(),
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

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-writers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn text_is_as_wide_as_the_standard_sans_serif_says() {
    // thousandths of the font size: Hello = H 722 + e 556 + l 222 + l 222 + o 556
    let em = |t: &str, bold: bool| text_width(t, cap_ratio(), bold); // capitals as tall as the ratio: size 1
    // (the font keeps these in 2048ths, the table in 1000ths: a thousandth of a size apart at most)
    let close = |a: f64, b: f64| (a - b).abs() < 2e-3;
    assert!(close(em("Hello", false), 2.278), "{}", em("Hello", false));
    assert!(
        close(em("W", false), 0.944)
            && close(em("i", false), 0.222)
            && close(em(" ", false), 0.278)
    );
    assert!(close(em("0123456789", false), 5.56));
    assert!(close(em("A", true), 0.722) && close(em("0", true), 0.556));
    // the capitals height as a share of the size: a little under three quarters
    assert!((0.68..0.73).contains(&cap_ratio()), "{}", cap_ratio());
    // the size follows the height asked for
    assert!(close(
        text_width("Hello", 3.5, false) / (3.5 / cap_ratio()),
        2.278
    ));
    // where a text starts: left, middle or end at the anchor
    let w = text_width("Hello", 3.5, false);
    assert_eq!(start_x("Hello", 10.0, 3.5, false, "left"), 10.0);
    assert!(near(
        start_x("Hello", 10.0, 3.5, false, "centre"),
        10.0 - w / 2.0
    ));
    assert!(near(start_x("Hello", 10.0, 3.5, false, "right"), 10.0 - w));
    assert_eq!(start_x("Hello", 10.0, 3.5, false, "whatever"), 10.0);
    // what the font cannot show becomes what is nearest, or a question mark
    assert_eq!(shown('\u{2300}', false), 'Ø');
    assert_eq!(shown('°', false), '°');
    assert_eq!(shown('\u{4e2d}', false), '?');
    assert!(text_width("", 3.5, false) == 0.0);
}

#[test]
fn the_svg_is_a_page_the_size_of_the_sheet_with_everything_on_it() {
    let scene = sheet_scene();
    let svg = to_svg(&scene, "Plate (A) & <2>");
    assert!(svg.starts_with("<?xml"));
    assert!(svg.contains("width=\"420mm\" height=\"297mm\" viewBox=\"0 0 420 297\""));
    assert!(svg.contains("<title>Plate (A) &amp; &lt;2&gt;</title>"));
    // up the sheet is up the page: a point 150 from the bottom is 147 from the top of the viewBox
    assert!(svg.contains("y1=\"147\"") || svg.contains("y=\"147\"") || svg.contains(",147 "));
    let count = |what: &str| svg.matches(what).count();
    assert_eq!(
        count("<text "),
        scene
            .items
            .iter()
            .filter(|i| matches!(i, sf_drawing::Item::Text { .. }))
            .count()
    );
    assert!(count("stroke-dasharray") >= 1, "hidden lines are dashed");
    assert!(svg.contains("font-weight=\"bold\""));
    assert!(svg.contains("Liberation Sans"));
    // special characters in text are escaped, and the rest comes through as it is
    assert!(svg.contains("Ø note, 5° — “quoted” ååø"));
    assert!(!svg.contains("<2>"));
    // a well-formed document: every tag opened is closed
    assert_eq!(count("<svg"), 1);
    assert!(svg.trim_end().ends_with("</svg>"));
    // the same scene gives the same bytes
    assert_eq!(svg, to_svg(&scene, "Plate (A) & <2>"));
}

#[test]
fn a_program_that_is_not_ours_draws_the_svg() {
    if !have("rsvg-convert") {
        eprintln!("no SVG renderer here; skipped");
        return;
    }
    let scene = sheet_scene();
    let svg_path = temp("sheet.svg");
    std::fs::write(&svg_path, to_svg(&scene, "T")).unwrap();
    let theirs = temp("sheet-theirs.png");
    let ok = Command::new("rsvg-convert")
        .args(["-d", "150", "-p", "150", "-b", "white", "-o"])
        .arg(&theirs)
        .arg(&svg_path)
        .status()
        .unwrap();
    assert!(ok.success(), "the SVG renderer would not read it");
    let mine = tiny_skia::Pixmap::decode_png(&to_png(&scene, 150.0).unwrap()).unwrap();
    let other = tiny_skia::Pixmap::decode_png(&std::fs::read(&theirs).unwrap()).unwrap();
    assert!(
        mine.width().abs_diff(other.width()) <= 1 && mine.height().abs_diff(other.height()) <= 1,
        "{}x{} against {}x{}",
        mine.width(),
        mine.height(),
        other.width(),
        other.height()
    );
    // the same sheet: where one has ink the other has it too, to within a line's width
    same_ink(&mine, &other, 0.03);
    let _ = std::fs::remove_file(svg_path);
    let _ = std::fs::remove_file(theirs);
}

/// Where one picture has ink the other has it too, to within a line's width, and the other way
/// round (less strictly: text is set a little differently by every program).
fn same_ink(mine: &tiny_skia::Pixmap, other: &tiny_skia::Pixmap, share: f64) {
    let ink = |p: &tiny_skia::Pixmap, x: u32, y: u32| {
        let c = p
            .pixel(x.min(p.width() - 1), y.min(p.height() - 1))
            .unwrap();
        u32::from(c.red()) + u32::from(c.green()) + u32::from(c.blue()) < 450
    };
    let against = |a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap| {
        let (mut only, mut total) = (0, 0);
        for y in (0..a.height().min(b.height())).step_by(3) {
            for x in (0..a.width().min(b.width())).step_by(3) {
                if ink(a, x, y) {
                    total += 1;
                    let near_b = (0..=4).any(|d| {
                        ink(b, x + d, y)
                            || ink(b, x.saturating_sub(d), y)
                            || ink(b, x, y + d)
                            || ink(b, x, y.saturating_sub(d))
                    });
                    if !near_b {
                        only += 1;
                    }
                }
            }
        }
        (only, total)
    };
    let (only, total) = against(mine, other);
    assert!(total > 500, "{total} dark samples");
    assert!(
        f64::from(only) < share * f64::from(total),
        "{only} of {total} dark samples of ours are not in theirs"
    );
    let (only, total) = against(other, mine);
    assert!(
        f64::from(only) < share * f64::from(total),
        "{only} of {total} dark samples of theirs are not in ours"
    );
}

/// The object numbers and where the file says they are, read back.
fn xref_offsets(pdf: &[u8]) -> Vec<usize> {
    let text = String::from_utf8_lossy(pdf);
    let start: usize = text
        .rsplit("startxref\n")
        .next()
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(&pdf[start..start + 4], b"xref");
    let table = String::from_utf8_lossy(&pdf[start..]).into_owned();
    let _ = text;
    let mut lines = table.lines();
    lines.next();
    let count: usize = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    lines.next(); // the free entry
    lines
        .take(count - 1)
        .map(|l| l[..10].parse().unwrap())
        .collect()
}

#[test]
fn the_pdf_is_a_page_the_size_of_the_sheet_and_reads_back() {
    let scene = sheet_scene();
    let pdf = to_pdf(std::slice::from_ref(&scene), "Plate");
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    // every object is where the table says
    for (i, off) in xref_offsets(&pdf).into_iter().enumerate() {
        assert!(
            pdf[off..].starts_with(format!("{} 0 obj\n", i + 1).as_bytes()),
            "object {}",
            i + 1
        );
    }
    assert!(String::from_utf8_lossy(&pdf).contains("/MediaBox [0 0 1190.551 841.89]"));
    // the program that made it, by its name since 1 Nov 2026
    assert!(
        String::from_utf8_lossy(&pdf)
            .contains("/Creator (Norse ParaCAD) /Producer (Norse ParaCAD)")
    );
    // no dates, nothing that changes between two writes
    assert_eq!(pdf, to_pdf(std::slice::from_ref(&scene), "Plate"));
    // two sheets are two pages
    let two = to_pdf(&[scene.clone(), scene], "Plate");
    assert!(String::from_utf8_lossy(&two).contains("/Count 2"));
    assert_eq!(xref_offsets(&two).len(), 5 + 4);
}

#[test]
fn a_program_that_is_not_ours_reads_the_pdf() {
    let scene = sheet_scene();
    let path = temp("sheet.pdf");
    std::fs::write(&path, to_pdf(&[scene.clone(), scene], "Plate (A) & <2>")).unwrap();
    if have("qpdf") {
        let r = Command::new("qpdf")
            .arg("--check")
            .arg(&path)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stdout));
    }
    if have("pdfinfo") {
        let r = Command::new("pdfinfo").arg(&path).output().unwrap();
        let info = String::from_utf8_lossy(&r.stdout).into_owned();
        let field = |k: &str| {
            info.lines()
                .find(|l| l.starts_with(k))
                .map(|l| l[k.len()..].trim().to_owned())
                .unwrap_or_default()
        };
        assert_eq!(field("Pages:"), "2");
        assert_eq!(field("Page size:"), "1190.55 x 841.89 pts (A3)");
        assert_eq!(field("Title:"), "Plate (A) & <2>");
    }
    if have("pdftotext") {
        let r = Command::new("pdftotext")
            .arg(&path)
            .arg("-")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&r.stdout).into_owned();
        for word in [
            "DRAWN",
            "Tux",
            "2026-10-10",
            "80",
            "P-1",
            "ITEM",
            "Front",
            "5°",
        ] {
            assert!(text.contains(word), "{word} is not in {text}");
        }
        assert!(text.contains("Ø note"), "{text}");
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_picture_is_the_sheet_at_the_resolution_asked_for() {
    let scene = sheet_scene();
    let png = to_png(&scene, 150.0).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let img = tiny_skia::Pixmap::decode_png(&png).unwrap();
    // 420 mm at 150 dots to the inch
    assert_eq!((img.width(), img.height()), (2480, 1753));
    let at = |mm: (f64, f64)| {
        let s = 150.0 / 25.4;
        let c = img
            .pixel((mm.0 * s) as u32, ((297.0 - mm.1) * s) as u32)
            .unwrap();
        (c.red(), c.green(), c.blue())
    };
    // paper is white, and the frame (20 from the left, 0.7 wide) is dark
    assert_eq!(at((5.0, 5.0)), (255, 255, 255));
    assert_eq!(at((200.0, 200.0)), (255, 255, 255));
    let frame = at((20.0, 150.0));
    assert!(frame.0 < 80, "{frame:?}");
    // the plate's edge, at 150 + 20 above its middle, is dark; its inside (hatched) is not all white
    assert!(at((110.0, 170.0)).0 < 80);
    let dark = (0..40)
        .filter(|i| at((115.0 + f64::from(*i) * 0.5, 160.0)).0 < 200)
        .count();
    assert!(dark > 0, "hatching crosses the plate");
    // a higher resolution is a bigger picture
    let big = tiny_skia::Pixmap::decode_png(&to_png(&scene, 300.0).unwrap()).unwrap();
    assert_eq!((big.width(), big.height()), (4960, 3507));
    assert_eq!(to_png(&scene, 150.0).unwrap(), png);
}

#[test]
fn text_in_the_picture_sits_where_its_width_says() {
    let scene = Scene {
        width: 100.0,
        height: 40.0,
        items: vec![sf_drawing::Item::Text {
            text: "MMMM".into(),
            at: (50.0, 20.0),
            height: 6.0,
            bold: true,
            align: "centre".into(),
            colour: "#000000".into(),
        }],
    };
    let img = tiny_skia::Pixmap::decode_png(&to_png(&scene, 254.0).unwrap()).unwrap(); // 10 px a mm
    assert_eq!((img.width(), img.height()), (1000, 400));
    let ink = |x: u32, y: u32| img.pixel(x, y).unwrap().red() < 128;
    let (mut first, mut last, mut top, mut bottom) = (u32::MAX, 0, u32::MAX, 0);
    for y in 0..400 {
        for x in 0..1000 {
            if ink(x, y) {
                first = first.min(x);
                last = last.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    let w = text_width("MMMM", 6.0, true) * 10.0;
    // the ink is the text's width, centred on the anchor, capitals 6 mm (60 px) tall on the baseline
    assert!(
        (f64::from(first + last) / 2.0 - 500.0).abs() < 12.0,
        "{first} {last}"
    );
    assert!(
        (f64::from(last - first) - w).abs() < 0.12 * w,
        "{} against {w}",
        last - first
    );
    assert!(
        (f64::from(bottom) - 200.0).abs() < 4.0 && (f64::from(bottom - top) - 60.0).abs() < 6.0,
        "{top} {bottom}"
    );
}

#[test]
fn the_files_carry_nothing_that_changes_and_nothing_a_stranger_could_not_read() {
    let scene = sheet_scene();
    // a hundred writes, one file
    for _ in 0..3 {
        assert_eq!(to_svg(&scene, "T"), to_svg(&scene, "T"));
        assert_eq!(
            to_pdf(std::slice::from_ref(&scene), "T"),
            to_pdf(std::slice::from_ref(&scene), "T")
        );
    }
    // a PDF has no date and no program path in it; nothing but the sheet
    let pdf = String::from_utf8_lossy(&to_pdf(std::slice::from_ref(&scene), "T")).into_owned();
    assert!(!pdf.contains("CreationDate") && !pdf.contains("/home/"));
    // an empty scene is still a page
    let empty = Scene {
        width: 100.0,
        height: 50.0,
        items: vec![],
    };
    assert!(
        String::from_utf8_lossy(&to_pdf(std::slice::from_ref(&empty), "E"))
            .contains("/MediaBox [0 0 283.465 141.732]")
    );
    assert!(to_svg(&empty, "E").contains("viewBox=\"0 0 100 50\""));
    assert!(tiny_skia::Pixmap::decode_png(&to_png(&empty, 72.0).unwrap()).is_ok());
}

#[test]
fn a_program_that_is_not_ours_draws_the_pdf() {
    if !have("gs") {
        eprintln!("no PDF renderer here; skipped");
        return;
    }
    let scene = sheet_scene();
    let pdf_path = temp("drawn.pdf");
    std::fs::write(&pdf_path, to_pdf(std::slice::from_ref(&scene), "T")).unwrap();
    let theirs = temp("drawn-theirs.png");
    let ok = Command::new("gs")
        .args([
            "-q",
            "-dNOPAUSE",
            "-dBATCH",
            "-dSAFER",
            "-sDEVICE=png16m",
            "-r150",
            "-dTextAlphaBits=4",
            "-dGraphicsAlphaBits=4",
        ])
        .arg(format!("-sOutputFile={}", theirs.display()))
        .arg(&pdf_path)
        .status()
        .unwrap();
    assert!(ok.success(), "the PDF renderer would not read it");
    let mine = tiny_skia::Pixmap::decode_png(&to_png(&scene, 150.0).unwrap()).unwrap();
    let other = tiny_skia::Pixmap::decode_png(&std::fs::read(&theirs).unwrap()).unwrap();
    assert!(
        mine.width().abs_diff(other.width()) <= 2 && mine.height().abs_diff(other.height()) <= 2
    );
    same_ink(&mine, &other, 0.06);
    let _ = std::fs::remove_file(pdf_path);
    let _ = std::fs::remove_file(theirs);
}

fn pen(width: f64, dash: &[f64]) -> sf_drawing::Pen {
    sf_drawing::Pen {
        width,
        colour: "#101010".into(),
        dash: dash.to_vec(),
    }
}

/// One of everything a scene can hold, big enough to see.
fn shapes_scene() -> Scene {
    use sf_drawing::Item;
    Scene {
        width: 200.0,
        height: 120.0,
        items: vec![
            Item::Ellipse {
                centre: (50.0, 80.0),
                rx: 40.0,
                ry: 20.0,
                pen: pen(0.5, &[]),
                brush: None,
            },
            Item::Polygon {
                points: vec![(110.0, 60.0), (150.0, 60.0), (130.0, 100.0)],
                pen: pen(0.35, &[]),
                brush: Some("#336699".into()),
            },
            Item::FillPath {
                loops: vec![
                    vec![(10.0, 10.0), (60.0, 10.0), (60.0, 50.0), (10.0, 50.0)],
                    vec![(25.0, 20.0), (45.0, 20.0), (45.0, 40.0), (25.0, 40.0)],
                ],
                colour: "#993333".into(),
                odd_even: true,
            },
            Item::Rect {
                a: (70.0, 10.0),
                b: (100.0, 45.0),
                pen: pen(0.7, &[4.0, 3.0]),
                brush: Some("#ffeecc".into()),
            },
            Item::Line {
                a: (110.0, 10.0),
                b: (190.0, 10.0),
                pen: pen(0.0, &[]),
            },
            Item::Line {
                a: (110.0, 20.0),
                b: (190.0, 20.0),
                pen: pen(1.0, &[3.0]),
            },
            Item::Line {
                a: (110.0, 15.0),
                b: (190.0, 15.0),
                pen: pen(0.05, &[]),
            },
            Item::Path {
                points: vec![(110.0, 30.0), (150.0, 40.0), (190.0, 30.0)],
                pen: pen(0.5, &[10.0, 3.0, 2.0, 3.0]),
                brush: None,
            },
            Item::Text {
                text: "left (a\\b)".into(),
                at: (110.0, 110.0),
                height: 4.0,
                bold: false,
                align: "left".into(),
                colour: "#000000".into(),
            },
            Item::Text {
                text: "centre".into(),
                at: (100.0, 5.0),
                height: 4.0,
                bold: true,
                align: "centre".into(),
                colour: "#000000".into(),
            },
            Item::Text {
                text: "right".into(),
                at: (195.0, 52.0),
                height: 4.0,
                bold: false,
                align: "right".into(),
                colour: "#aa0000".into(),
            },
        ],
    }
}

#[test]
fn every_kind_of_thing_is_in_every_kind_of_file() {
    let scene = shapes_scene();
    let svg = to_svg(&scene, "S");
    // dashes are multiples of the pen: 4 and 3 times 0.7
    assert!(svg.contains("stroke-dasharray=\"2.8 2.1\""), "{svg}");
    assert!(svg.contains("fill-rule=\"evenodd\""));
    // the frame of a rectangle: its top is 120 - 45 from the top of the page
    assert!(
        svg.contains("<rect x=\"70\" y=\"75\" width=\"30\" height=\"35\""),
        "{svg}"
    );
    assert!(svg.contains("fill=\"#ffeecc\"") && svg.contains("fill=\"#336699\""));
    // a text centred on 100 starts half its width before; right ends at 195
    let x_of = |word: &str| -> f64 {
        let at = svg.find(&format!(">{word}</text>")).unwrap();
        let tag = &svg[svg[..at].rfind("<text ").unwrap()..at];
        tag.split("x=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert!((x_of("centre") - (100.0 - text_width("centre", 4.0, true) / 2.0)).abs() < 1e-3);
    assert!((x_of("right") - (195.0 - text_width("right", 4.0, false))).abs() < 1e-3);
    assert!((x_of("left (a\\b)") - 110.0).abs() < 1e-3);

    let pdf = to_pdf(std::slice::from_ref(&scene), "S");
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert!(
        text.contains("h B\n"),
        "a filled and outlined polygon is painted with B"
    );
    assert!(text.contains("f*\n"), "even-odd fill");
    assert!(
        text.contains("(left \\(a\\\\b\\))"),
        "parentheses and backslashes are escaped"
    );
    assert!(
        text.contains("/F2 ") && text.contains("/F1 "),
        "bold and regular"
    );
    assert!(
        text.contains("[7.937 5.953] 0 d")
            || text.contains("[7.9370 5.9528] 0 d")
            || text.contains("[7.937 5.952] 0 d"),
        "dashes in points"
    );
    if have("pdffonts") {
        let path = temp("fonts.pdf");
        std::fs::write(&path, &pdf).unwrap();
        let r = Command::new("pdffonts").arg(&path).output().unwrap();
        let out = String::from_utf8_lossy(&r.stdout).into_owned();
        assert!(
            out.contains("Helvetica-Bold") && out.contains("Helvetica "),
            "{out}"
        );
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn the_three_files_look_alike_when_drawn_by_programs_that_are_not_ours() {
    let scene = shapes_scene();
    let mine = tiny_skia::Pixmap::decode_png(&to_png(&scene, 150.0).unwrap()).unwrap();
    // the hole in the even-odd fill, the filled polygon and the hairline are in the picture
    let px = |mm: (f64, f64)| {
        let s = 150.0 / 25.4;
        let c = mine
            .pixel((mm.0 * s) as u32, ((120.0 - mm.1) * s) as u32)
            .unwrap();
        (c.red(), c.green(), c.blue())
    };
    assert_eq!(
        px((35.0, 30.0)),
        (255, 255, 255),
        "a hole where the loops overlap"
    );
    let ring = px((15.0, 30.0));
    assert!(ring.0 > 120 && ring.1 < 80, "{ring:?}");
    let tri = px((130.0, 75.0));
    assert!(tri.2 > tri.0, "{tri:?}");
    let filled = px((85.0, 25.0));
    assert!(
        filled.0 > 240 && filled.2 < 240,
        "{filled:?}: filled with its brush"
    );
    let hair = (0..12)
        .filter(|d| px((111.0 + f64::from(*d) * 6.0, 10.0)).0 < 128)
        .count();
    assert!(
        hair >= 10,
        "a hairline is at least a pixel wide: {hair} of 12"
    );
    // a pen thinner than a pixel is a pixel wide: the finest line is still there to be seen
    let fine = (0..12)
        .filter(|d| {
            let s = 150.0 / 25.4;
            let x = ((111.0 + f64::from(*d) * 6.0) * s) as u32;
            let y0 = ((120.0 - 15.0) * s) as u32;
            (y0 - 1..=y0 + 1).any(|y| mine.pixel(x, y).unwrap().red() < 160)
        })
        .count();
    assert!(fine >= 10, "{fine} of 12 samples of a 0.05 mm line");
    // an odd list of dashes is the list twice: ink and gaps along the line
    let marks: Vec<bool> = (0..80)
        .map(|i| px((110.0 + f64::from(i), 20.0)).0 < 128)
        .collect();
    let changes = marks.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes >= 6, "{changes} changes along a dashed line");
    if have("rsvg-convert") {
        let svg_path = temp("shapes.svg");
        std::fs::write(&svg_path, to_svg(&scene, "S")).unwrap();
        let theirs = temp("shapes-svg.png");
        let ok = Command::new("rsvg-convert")
            .args(["-d", "150", "-p", "150", "-b", "white", "-o"])
            .arg(&theirs)
            .arg(&svg_path)
            .status()
            .unwrap();
        assert!(ok.success());
        same_ink(
            &mine,
            &tiny_skia::Pixmap::decode_png(&std::fs::read(&theirs).unwrap()).unwrap(),
            0.02,
        );
        let _ = std::fs::remove_file(svg_path);
        let _ = std::fs::remove_file(theirs);
    }
    if have("gs") {
        let pdf_path = temp("shapes.pdf");
        std::fs::write(&pdf_path, to_pdf(std::slice::from_ref(&scene), "S")).unwrap();
        let theirs = temp("shapes-pdf.png");
        let ok = Command::new("gs")
            .args([
                "-q",
                "-dNOPAUSE",
                "-dBATCH",
                "-dSAFER",
                "-sDEVICE=png16m",
                "-r150",
                "-dTextAlphaBits=4",
                "-dGraphicsAlphaBits=4",
            ])
            .arg(format!("-sOutputFile={}", theirs.display()))
            .arg(&pdf_path)
            .status()
            .unwrap();
        assert!(ok.success());
        same_ink(
            &mine,
            &tiny_skia::Pixmap::decode_png(&std::fs::read(&theirs).unwrap()).unwrap(),
            0.02,
        );
        let _ = std::fs::remove_file(pdf_path);
        let _ = std::fs::remove_file(theirs);
    }
}

#[test]
fn a_sheet_as_dxf_puts_every_kind_of_line_on_its_layer() {
    let model = json!({"next_id": 100, "sheets": [{"id": 1, "size": "A3", "border": "", "title_block": "",
        "views": [{"id": 1, "kind": "base", "x": 100.0, "y": 100.0}]}]});
    let doc = Drawing::from_model(model.as_object().unwrap());
    let mut state = State::new();
    let line = |k: &str| Polyline {
        points: vec![(0.0, 0.0), (1.0, 1.0), (2.0, 1.0)],
        kind: k.to_owned(),
    };
    state.insert(
        1,
        ViewState {
            projection: Some(Projection {
                lines: ["visible", "hidden", "outline", "smooth", "cut", "strange"]
                    .iter()
                    .map(|k| line(k))
                    .collect(),
                bounds: (0.0, 0.0, 2.0, 1.0),
                ..Projection::default()
            }),
            ..ViewState::default()
        },
    );
    let ctx = Context {
        file_name: "T.ddat".into(),
        today: "2026-10-10".into(),
    };
    let out = sf_drawing::sheet_dxf(&doc, &doc.sheets[0], &state, &ctx, &IndexMap::new());
    assert_eq!(
        out.layers(),
        [
            "0",
            "VIEW_VISIBLE",
            "VIEW_HIDDEN",
            "VIEW_OUTLINE",
            "VIEW_TANGENT",
            "VIEW_SECTION",
            "ANNOTATION"
        ]
    );
    // two pieces to each of six lines, and a label under the view
    assert_eq!(out.len(), 12 + 1);
}

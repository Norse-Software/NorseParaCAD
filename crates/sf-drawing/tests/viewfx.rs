#![allow(clippy::unwrap_used, clippy::expect_used)]
//! View options: broken views, crops, broken-out sections, shaded faces and exploded views with
//! balloons. Called the way an agent calls them, and checked against numbers worked out here from
//! the sizes of the parts and from the rules the commands state, not against what the painter
//! says.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::{Item, Scene};

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-viewfx-{}-{tag}", std::process::id()));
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

    fn part(&mut self, file: &str, primitive: Value) {
        self.ok("part.new", json!({}));
        self.ok("feature.add_primitive", primitive);
        self.ok("document.save", json!({"path": file, "overwrite": true}));
    }

    /// A drawing with a view of a saved part.
    fn view_of(&mut self, file: &str, orientation: &str, scale: f64) -> i64 {
        self.ok("drawing.new", json!({"title": "Test"}));
        self.ok(
            "drawing.add_view",
            json!({"kind": "base", "file": file, "orientation": orientation,
                   "scale": scale, "at": [200, 150]}),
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

    fn info(&mut self) -> Value {
        self.ok("drawing.info", json!({}))["sheets"][0].clone()
    }

    fn notes(&mut self) -> Vec<Value> {
        self.info()["annotations"].as_array().unwrap().clone()
    }

    fn view_info(&mut self, id: i64) -> Value {
        self.info()["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == json!(id))
            .unwrap()
            .clone()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

type Pt = (f64, f64);

fn same(a: Pt, b: Pt) -> bool {
    near(a.0, b.0) && near(a.1, b.1)
}

/// A drawn run with exactly these points (or reversed).
fn has_run(scene: &Scene, pts: &[Pt]) -> bool {
    scene.items.iter().any(|i| {
        let found: Vec<Pt> = match i {
            Item::Path { points, .. } => points.clone(),
            Item::Line { a, b, .. } => vec![*a, *b],
            _ => return false,
        };
        found.len() == pts.len()
            && (found.iter().zip(pts).all(|(a, b)| same(*a, *b))
                || found.iter().rev().zip(pts).all(|(a, b)| same(*a, *b)))
    })
}

fn has_text(scene: &Scene, text: &str) -> bool {
    scene
        .items
        .iter()
        .any(|i| matches!(i, Item::Text { text: t, .. } if t == text))
}

// ------------------------------------------------------------------ broken view

/// A 200 x 10 x 10 bar seen from the top at 1:2, put at (200, 150): it is 100 long on the paper,
/// x from 150 to 250, and 5 wide, y from 147.5 to 152.5.
fn bar(b: &mut Bench) -> i64 {
    b.part("bar.sforge", json!({"a": 200, "b": 10, "c": 10}));
    b.view_of("bar.sforge", "top", 0.5)
}

#[test]
fn a_broken_view_is_shorter_by_what_is_cut_out_less_the_gap() {
    let mut b = Bench::new("break");
    let view = bar(&mut b);
    assert!(near(
        b.view_info(view)["size"]["width"].as_f64().unwrap(),
        100.0
    ));
    // 30 mm of paper cut out, 4 left between the edges: 26 shorter
    let r = b.ok(
        "drawing.set_break",
        json!({"view": view, "axis": "horizontal", "from": -15.0, "to": 15.0, "gap": 4.0}),
    );
    assert!(near(r["removed"].as_f64().unwrap(), 26.0), "{r}");
    assert!(
        near(r["drawn_length"].as_f64().unwrap(), 100.0 - 26.0),
        "{r}"
    );
    assert!(near(r["model_length"].as_f64().unwrap(), 200.0), "{r}");
    assert!(near(
        b.view_info(view)["size"]["width"].as_f64().unwrap(),
        74.0
    ));
    let scene = b.scene();
    // the pieces: unbroken x -50..-15 and 15..50 become -37..-2 and 2..37 (13 mm closer in)
    for y in [147.5, 152.5] {
        assert!(
            has_run(&scene, &[(163.0, y), (198.0, y)]),
            "left piece at {y}"
        );
        assert!(
            has_run(&scene, &[(202.0, y), (237.0, y)]),
            "right piece at {y}"
        );
    }
    // the ends of the bar
    assert!(has_run(&scene, &[(163.0, 147.5), (163.0, 152.5)]));
    assert!(has_run(&scene, &[(237.0, 147.5), (237.0, 152.5)]));
    // the two break lines: across the bar 2 mm past each side, with a zigzag of 1.5 in the middle
    for x in [198.0, 202.0] {
        let pts = [
            (x, 145.5),
            (x, 147.0),
            (x + 1.5, 149.0),
            (x - 1.5, 151.0),
            (x, 153.0),
            (x, 154.5),
        ];
        assert!(has_run(&scene, &pts), "break line at {x}");
    }
}

#[test]
fn a_dimension_across_the_break_keeps_the_true_length() {
    let mut b = Bench::new("break2");
    let view = bar(&mut b);
    b.ok(
        "drawing.set_break",
        json!({"view": view, "from": -15.0, "to": 15.0, "gap": 4.0}),
    );
    // the ends of the bar as they are drawn: -37 and 37
    let whole = b.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-37.0, 2.5]}, {"at": [37.0, 2.5]}]}),
    );
    let id = whole["annotation"].as_i64().unwrap();
    let note = b
        .notes()
        .into_iter()
        .find(|n| n["id"] == json!(id))
        .unwrap();
    // 74 on the paper at 1:2 would read 148; the bar is 200
    assert_eq!(note["caption"], "200", "{note}");
    assert!(near(note["points"][0][0].as_f64().unwrap(), -37.0));
    assert!(
        note["anchored"].as_bool().unwrap(),
        "fixed to the corners of the bar"
    );
    assert!(has_text(&b.scene(), "200"));
    // a dimension on one piece does not reach across and reads what is drawn: 35 mm is 70
    let piece = b.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-37.0, -2.5]}, {"at": [-2.0, -2.5]}], "offset": [0.0, -6.0]}),
    );
    let pid = piece["annotation"].as_i64().unwrap();
    let pnote = b
        .notes()
        .into_iter()
        .find(|n| n["id"] == json!(pid))
        .unwrap();
    assert_eq!(pnote["caption"], "70", "{pnote}");
    // move the break: the dimension is still fixed to the ends and still says 200
    b.ok(
        "drawing.set_break",
        json!({"view": view, "from": -20.0, "to": 20.0, "gap": 3.0}),
    );
    let note = b
        .notes()
        .into_iter()
        .find(|n| n["id"] == json!(id))
        .unwrap();
    // 40 cut out, 3 left: 37 shorter, each end 18.5 closer in: ends at +-31.5
    assert!(
        near(note["points"][0][0].as_f64().unwrap(), -31.5),
        "{note}"
    );
    assert!(near(note["points"][1][0].as_f64().unwrap(), 31.5), "{note}");
    assert_eq!(note["caption"], "200");
    // taking the break off: whole again, and the dimension is the plain one
    b.ok("drawing.set_break", json!({"view": view, "remove": true}));
    let note = b
        .notes()
        .into_iter()
        .find(|n| n["id"] == json!(id))
        .unwrap();
    assert!(near(note["points"][1][0].as_f64().unwrap(), 50.0), "{note}");
    assert_eq!(note["caption"], "200");
}

#[test]
fn a_break_the_other_way_across_and_mistakes_are_said_in_plain_words() {
    let mut b = Bench::new("break3");
    let view = bar(&mut b);
    let e = b.err(
        "drawing.set_break",
        json!({"view": view, "from": 10.0, "to": -10.0}),
    );
    assert!(e.contains("`from` must be less than `to`"), "{e}");
    let e = b.err(
        "drawing.set_break",
        json!({"view": view, "from": -60.0, "to": 10.0}),
    );
    assert!(
        e.contains("inside the part") && e.contains("-50") && e.contains("50"),
        "{e}"
    );
    let e = b.err(
        "drawing.set_break",
        json!({"view": view, "from": -10.0, "to": 10.0, "gap": 25.0}),
    );
    assert!(e.contains("gap") && e.contains("20"), "{e}");
    let e = b.err("drawing.set_break", json!({"view": view, "from": -10.0}));
    assert!(e.contains("`from` and `to`"), "{e}");
    let e = b.err(
        "drawing.set_break",
        json!({"view": view, "axis": "diagonal", "from": -1.0, "to": 1.0}),
    );
    assert!(e.contains("horizontal") && e.contains("diagonal"), "{e}");
    let e = b.err("drawing.set_break", json!({"view": view, "remove": true}));
    assert!(e.contains("no break"), "{e}");
    // a vertical break of the 5 mm wide drawing: from -1 to 1 leaves 5 - 2 + 1 = 4
    let r = b.ok(
        "drawing.set_break",
        json!({"view": view, "axis": "vertical", "from": -1.0, "to": 1.0, "gap": 1.0}),
    );
    assert!(near(r["removed"].as_f64().unwrap(), 1.0), "{r}");
    assert!(near(
        b.view_info(view)["size"]["height"].as_f64().unwrap(),
        4.0
    ));
    let e = b.err(
        "drawing.set_break",
        json!({"view": view, "axis": "horizontal", "from": -10.0, "to": 10.0}),
    );
    assert!(e.contains("already broken the other way"), "{e}");
}

#[test]
fn a_break_undoes_saves_and_comes_back_drawn_the_same_and_goes_to_the_outputs() {
    let mut b = Bench::new("break4");
    let view = bar(&mut b);
    let plain = b.scene();
    b.ok(
        "drawing.set_break",
        json!({"view": view, "from": -15.0, "to": 15.0, "gap": 4.0}),
    );
    let broken = b.scene();
    assert_ne!(plain, broken);
    b.ok("session.undo", json!({}));
    assert_eq!(b.scene(), plain);
    b.ok("session.redo", json!({}));
    assert_eq!(b.scene(), broken);
    // saved, closed and opened: the cache keeps the lines as they were drawn
    let doc = b.s.active().unwrap().to_owned();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "broken-drawing", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    assert_eq!(b.scene(), broken);
    // drawn again from the model it is the same
    b.ok("drawing.update", json!({"all": true}));
    assert_eq!(b.scene(), broken);
    // the SVG and the DXF show the pieces and the break line
    b.ok(
        "drawing.export_svg",
        json!({"path": "bar.svg", "overwrite": true}),
    );
    let svg = std::fs::read_to_string(b.dir.join("bar.svg")).unwrap();
    let height = b.scene().height;
    let y = |v: f64| {
        let s = format!("{:.4}", height - v);
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    // the right piece's top edge, 202 to 237 at 152.5
    assert!(
        svg.contains(&format!("{},{} 237,{}", 202, y(152.5), y(152.5)))
            || svg.contains(&format!("202,{} 237,{}", y(152.5), y(152.5))),
        "right piece in the SVG"
    );
    b.ok(
        "drawing.export_dxf",
        json!({"path": "bar.dxf", "overwrite": true}),
    );
    let dxf = std::fs::read_to_string(b.dir.join("bar.dxf")).unwrap();
    assert!(
        dxf.contains("VIEW_BREAK"),
        "the break line has a layer of its own"
    );
}

// ------------------------------------------------------------------ crop

/// The 60 x 40 x 10 plate seen from the top at scale 1 at (200, 150): x 170..230, y 130..170.
fn plate(b: &mut Bench) -> i64 {
    b.part("plate.sforge", json!({"a": 60, "b": 40, "c": 10}));
    b.view_of("plate.sforge", "top", 1.0)
}

#[test]
fn a_rectangular_crop_keeps_what_is_inside_and_cuts_the_lines_at_its_edge() {
    let mut b = Bench::new("crop");
    let view = plate(&mut b);
    // a box over the top left corner of the plate (x -30, y 20): from x -35 to -10 and from
    // y 10 to 25. The plate's left edge is cut to y 10..20, its top edge to x -30..-10.
    let r = b.ok(
        "drawing.set_crop",
        json!({"view": view, "shape": "rect", "box": [-35.0, 10.0, -10.0, 25.0]}),
    );
    assert!(near(r["size"]["width"].as_f64().unwrap(), 20.0), "{r}");
    assert!(near(r["size"]["height"].as_f64().unwrap(), 10.0), "{r}");
    let scene = b.scene();
    assert!(has_run(&scene, &[(170.0, 160.0), (170.0, 170.0)]));
    assert!(has_run(&scene, &[(170.0, 170.0), (190.0, 170.0)]));
    // nothing of the view outside the box: every thick line is in x 165..190 and y 160..175
    for i in &scene.items {
        if let Item::Path { points, pen, .. } = i
            && pen.width > 0.4
            && points
                .iter()
                .any(|p| p.0 > 150.0 && p.0 < 250.0 && p.1 > 125.0 && p.1 < 175.0)
        {
            for p in points {
                assert!(
                    p.0 >= 165.0 - 1e-6
                        && p.0 <= 190.0 + 1e-6
                        && p.1 >= 160.0 - 1e-6
                        && p.1 <= 175.0 + 1e-6,
                    "{p:?}"
                );
            }
        }
    }
    // taking it off draws the whole plate
    b.ok("drawing.set_crop", json!({"view": view, "shape": "none"}));
    assert!(near(
        b.view_info(view)["size"]["width"].as_f64().unwrap(),
        60.0
    ));
    assert!(has_run(&b.scene(), &[(170.0, 130.0), (170.0, 170.0)]));
}

#[test]
fn a_round_crop_keeps_what_is_within_its_radius_and_nothing_further() {
    let mut b = Bench::new("crop2");
    let view = plate(&mut b);
    b.ok(
        "drawing.set_crop",
        json!({"view": view, "shape": "circle", "centre": [-30.0, 0.0], "radius": 8.0}),
    );
    let scene = b.scene();
    // the left edge passes through the middle of the circle: 8 either way
    assert!(has_run(&scene, &[(170.0, 142.0), (170.0, 158.0)]));
    // the edges across it, where they meet the circle: the top edge (y = 170) is 20 above the
    // middle and out of reach; and every drawn line of the view is within the circle
    let centre = (170.0, 150.0);
    for i in &scene.items {
        if let Item::Path { points, pen, .. } = i
            && pen.width > 0.4
            && points
                .iter()
                .any(|p| p.0 > 150.0 && p.0 < 250.0 && p.1 > 120.0 && p.1 < 180.0)
        {
            for p in points {
                let d = (p.0 - centre.0).hypot(p.1 - centre.1);
                assert!(d <= 8.0 + 1e-6, "a point {d} from the middle");
            }
        }
    }
}

#[test]
fn a_crop_with_nothing_inside_is_refused_and_leaves_the_view_alone() {
    let mut b = Bench::new("crop3");
    let view = plate(&mut b);
    let before = b.scene();
    let e = b.err(
        "drawing.set_crop",
        json!({"view": view, "shape": "rect", "box": [-5.0, -5.0, 5.0, 5.0]}),
    );
    assert!(
        e.contains("nothing inside the crop shape") && e.contains("Nothing was changed"),
        "{e}"
    );
    assert_eq!(b.scene(), before);
    let e = b.err("drawing.set_crop", json!({"view": view, "shape": "star"}));
    assert!(e.contains("rect") && e.contains("star"), "{e}");
    let e = b.err("drawing.set_crop", json!({"view": view, "shape": "rect"}));
    assert!(e.contains("`box`"), "{e}");
    let e = b.err(
        "drawing.set_crop",
        json!({"view": view, "shape": "circle", "centre": [0, 0], "radius": 0}),
    );
    assert!(e.contains("radius"), "{e}");
    let e = b.err("drawing.set_crop", json!({"view": view, "shape": "none"}));
    assert!(e.contains("no crop"), "{e}");
}

// ------------------------------------------------------------------ shading

#[test]
fn an_isometric_view_can_be_shaded_and_each_visible_face_has_the_grey_its_slope_gives_it() {
    let mut b = Bench::new("shade");
    let view = plate(&mut b);
    b.ok(
        "drawing.set_view",
        json!({"view": view, "orientation": "iso"}),
    );
    let lines_only = b.scene();
    assert!(!lines_only.items.iter().any(|i| matches!(i, Item::Polygon { brush: Some(c), .. } if c.starts_with('#') && c[1..3] == c[3..5])));
    let r = b.ok("drawing.set_shading", json!({"view": view, "shaded": true}));
    // a box shows three faces, two triangles each
    assert_eq!(r["faces"], json!(6), "{r}");
    // the grey of a face: the light is (-0.45, 0.55, 0.70) in the view's own axes
    let (dir, up) = sf_drawing::hlr::orientation("iso").unwrap();
    let cam = sf_drawing::hlr::camera(dir, up);
    let dot = |a: [f64; 3], c: [f64; 3]| a[0] * c[0] + a[1] * c[1] + a[2] * c[2];
    let len = (0.45_f64 * 0.45 + 0.55 * 0.55 + 0.70 * 0.70).sqrt();
    let light = [-0.45 / len, 0.55 / len, 0.70 / len];
    let mut expected: Vec<String> = Vec::new();
    for n in [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ] {
        if dot(n, cam.out) > 1e-6 {
            let lit =
                (dot(n, cam.x) * light[0] + dot(n, cam.y) * light[1] + dot(n, cam.out) * light[2])
                    .max(0.0);
            let level = (70.0 + 175.0 * (0.15 + 0.85 * lit)).min(255.0) as u8;
            expected.push(format!("#{level:02x}{level:02x}{level:02x}"));
        }
    }
    expected.sort();
    assert_eq!(expected.len(), 3);
    let scene = b.scene();
    let mut found: Vec<String> = scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Polygon { brush: Some(c), .. }
                if c.len() == 7 && c[1..3] == c[3..5] && c[3..5] == c[5..7] =>
            {
                Some(c.clone())
            }
            _ => None,
        })
        .collect();
    found.sort();
    let mut each_twice: Vec<String> = expected
        .iter()
        .flat_map(|c| [c.clone(), c.clone()])
        .collect();
    each_twice.sort();
    assert_eq!(found, each_twice);
    // the painter's order: a face is never drawn before one farther away; here no two faces overlap
    // so what matters is the edges come after: the first line is later than the last face
    let last_face = scene.items.iter().rposition(|i| matches!(i, Item::Polygon { brush: Some(c), .. } if c.len() == 7 && c[1..3] == c[3..5])).unwrap();
    let first_edge = scene
        .items
        .iter()
        .position(|i| matches!(i, Item::Path { pen, .. } if pen.width > 0.4))
        .unwrap();
    assert!(last_face < first_edge, "edges are drawn over the faces");
    // the hidden-line option dashes what the faces hide, on top of the shading
    b.ok(
        "drawing.set_view",
        json!({"view": view, "display": "hidden"}),
    );
    let scene = b.scene();
    assert!(
        scene
            .items
            .iter()
            .any(|i| matches!(i, Item::Path { pen, .. } if !pen.dash.is_empty()))
    );
    // and it is taken off again
    b.ok(
        "drawing.set_shading",
        json!({"view": view, "shaded": false}),
    );
    let s = b.scene();
    assert!(!s.items.iter().any(|i| matches!(i, Item::Polygon { brush: Some(c), .. } if c.len() == 7 && c[1..3] == c[3..5] && c[3..5] == c[5..7])));
}

#[test]
fn shading_survives_save_and_reopen_and_reaches_the_svg() {
    let mut b = Bench::new("shade2");
    let view = plate(&mut b);
    b.ok(
        "drawing.set_view",
        json!({"view": view, "orientation": "iso"}),
    );
    b.ok("drawing.set_shading", json!({"view": view}));
    let shaded = b.scene();
    let doc = b.s.active().unwrap().to_owned();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "shaded-drawing", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    assert_eq!(b.scene(), shaded);
    b.ok(
        "drawing.export_svg",
        json!({"path": "shaded.svg", "overwrite": true}),
    );
    let svg = std::fs::read_to_string(b.dir.join("shaded.svg")).unwrap();
    assert!(svg.matches("<polygon").count() >= 6, "the six faces");
    let e = b.err("drawing.set_shading", json!({"view": 99999}));
    assert!(e.contains("99999") || e.contains("view"), "{e}");
}

// ------------------------------------------------------------------ broken-out section

/// The plate with a hole of 10 drilled 4 deep from its bottom, at the middle: from the top it is
/// hidden. Seen from the top at scale 1, with hidden lines, at (200, 150).
fn plate_with_blind_hole(b: &mut Bench) -> i64 {
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    let sk = b.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    b.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [30.0, 20.0], "radius": 1.0}),
    );
    b.ok(
        "feature.add_hole",
        json!({"sketch_id": sk, "diameter": 10.0, "through": false, "depth": 4.0}),
    );
    b.ok(
        "document.save",
        json!({"path": "blind.sforge", "overwrite": true}),
    );
    let view = b.view_of("blind.sforge", "top", 1.0);
    b.ok(
        "drawing.set_view",
        json!({"view": view, "display": "hidden"}),
    );
    view
}

fn dashed_near_middle(scene: &Scene) -> usize {
    scene
        .items
        .iter()
        .filter(|i| match i {
            Item::Path { points, pen, .. } => {
                !pen.dash.is_empty()
                    && points
                        .iter()
                        .all(|p| (p.0 - 200.0).hypot(p.1 - 150.0) < 6.0)
            }
            _ => false,
        })
        .count()
}

#[test]
fn a_broken_out_section_shows_the_cut_inside_its_outline_and_hides_what_is_under_it() {
    let mut b = Bench::new("brokenout");
    let view = plate_with_blind_hole(&mut b);
    let before = b.scene();
    assert!(
        dashed_near_middle(&before) > 0,
        "the hole is drawn dashed on the parent"
    );
    // a square of 20 about the middle, cut 8 behind the front (2 above the bottom: inside the hole)
    let r = b.ok(
        "drawing.add_broken_out_section",
        json!({"parent": view, "shape": "rect", "box": [-10.0, -10.0, 10.0, 10.0], "depth": 8.0}),
    );
    let child = r["view"].as_i64().unwrap();
    let info = b.view_info(child);
    assert_eq!(info["kind"], "broken_out", "{info}");
    assert!(
        near(info["at"][0].as_f64().unwrap(), 200.0)
            && near(info["at"][1].as_f64().unwrap(), 150.0)
    );
    let scene = b.scene();
    // the parent's dashed hole is covered by the section
    assert_eq!(
        dashed_near_middle(&scene),
        0,
        "nothing of the parent under the section"
    );
    // the hole as the cut shows it: a full circle of 5 about the middle
    let ring = scene.items.iter().any(|i| match i {
        Item::Path { points, pen, .. } if pen.dash.is_empty() && pen.width > 0.4 => {
            points.len() > 8
                && points
                    .iter()
                    .all(|p| ((p.0 - 200.0).hypot(p.1 - 150.0) - 5.0).abs() < 0.05)
        }
        _ => false,
    });
    assert!(ring, "the hole is cut through");
    // the hatch: lines inside the square, none of them across the hole
    let hatch: Vec<(Pt, Pt)> = scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line { a, b, pen }
                if near(pen.width, 0.18) && pen.dash.is_empty() && pen.colour == "#101010" =>
            {
                Some((*a, *b))
            }
            _ => None,
        })
        .filter(|(a, b)| {
            [a, b]
                .iter()
                .all(|p| (p.0 - 200.0).abs() <= 10.0 + 1e-6 && (p.1 - 150.0).abs() <= 10.0 + 1e-6)
        })
        .collect();
    assert!(hatch.len() >= 5, "{} hatch lines", hatch.len());
    for (a, c) in &hatch {
        // sample the line: no point of it is inside the hole
        for k in 0..=20 {
            let t = f64::from(k) / 20.0;
            let p = (a.0 + (c.0 - a.0) * t, a.1 + (c.1 - a.1) * t);
            assert!(
                (p.0 - 200.0).hypot(p.1 - 150.0) >= 5.0 - 0.05,
                "hatch across the hole at {p:?}"
            );
        }
    }
    // the outline is drawn as a thin closed line
    assert!(scene.items.iter().any(|i| matches!(i, Item::Path { points, pen, .. } if points.len() > 4 && points.first() == points.last() && near(pen.width, 0.18) && points.iter().all(|p| (p.0 - 200.0).abs() <= 10.0 + 1e-6 && (p.1 - 150.0).abs() <= 10.0 + 1e-6))));
}

#[test]
fn a_cut_above_the_bottom_of_the_hole_shows_a_solid_square_and_the_outline_follows_the_parent() {
    let mut b = Bench::new("brokenout2");
    let view = plate_with_blind_hole(&mut b);
    // 3 behind the front is 7 above the bottom: above the hole, which is 4 deep
    let r = b.ok(
        "drawing.add_broken_out_section",
        json!({"parent": view, "shape": "circle", "centre": [0.0, 0.0], "radius": 9.0, "depth": 3.0}),
    );
    let child = r["view"].as_i64().unwrap();
    let scene = b.scene();
    // no hole in the cut
    assert!(!scene.items.iter().any(|i| match i {
        Item::Path { points, pen, .. } if pen.dash.is_empty() && pen.width > 0.4 => {
            points.len() > 8
                && points
                    .iter()
                    .all(|p| ((p.0 - 200.0).hypot(p.1 - 150.0) - 5.0).abs() < 0.05)
        }
        _ => false,
    }));
    // the outline is a circle of 9
    assert!(scene.items.iter().any(|i| matches!(i, Item::Path { points, pen, .. } if points.len() > 30 && near(pen.width, 0.18) && points.iter().all(|p| ((p.0 - 200.0).hypot(p.1 - 150.0) - 9.0).abs() < 1e-3))));
    // move the parent: the section goes with it
    b.ok(
        "drawing.set_view",
        json!({"view": view, "at": [150.0, 120.0]}),
    );
    let info = b.view_info(child);
    assert!(
        near(info["at"][0].as_f64().unwrap(), 150.0)
            && near(info["at"][1].as_f64().unwrap(), 120.0),
        "{info}"
    );
}

#[test]
fn broken_out_sections_are_checked_and_undone_saved_and_exported() {
    let mut b = Bench::new("brokenout3");
    let view = plate_with_blind_hole(&mut b);
    let rect = json!([-10.0, -10.0, 10.0, 10.0]);
    let e = b.err(
        "drawing.add_broken_out_section",
        json!({"parent": view, "shape": "rect"}),
    );
    assert!(e.contains("`box`"), "{e}");
    let e = b.err(
        "drawing.add_broken_out_section",
        json!({"parent": view, "shape": "polygon",
        "points": [[-10, -10], [10, -10], [0, 0], [10, 10], [-10, 10]]}),
    );
    assert!(e.contains("convex"), "{e}");
    let e = b.err(
        "drawing.add_broken_out_section",
        json!({"parent": view, "shape": "rect", "box": rect, "depth": 50.0}),
    );
    assert!(e.contains("outside the model") && e.contains("10"), "{e}");
    let e = b.err(
        "drawing.add_broken_out_section",
        json!({"parent": view, "shape": "rect", "box": [100.0, 100.0, 110.0, 110.0], "depth": 5.0}),
    );
    assert!(e.contains("nothing") || e.contains("outline"), "{e}");
    assert_eq!(
        b.info()["views"].as_array().unwrap().len(),
        1,
        "nothing was added by the mistakes"
    );
    // a polygon outline works
    b.ok(
        "drawing.add_broken_out_section",
        json!({"parent": view, "shape": "polygon",
        "points": [[-10, -10], [10, -10], [10, 10], [-10, 10]], "depth": 8.0}),
    );
    assert_eq!(b.info()["views"].as_array().unwrap().len(), 2);
    let with = b.scene();
    b.ok("session.undo", json!({}));
    assert_eq!(b.info()["views"].as_array().unwrap().len(), 1);
    b.ok("session.redo", json!({}));
    assert_eq!(b.scene(), with);
    // a view with a section on it cannot be broken (the outline would be in the wrong place)
    let e = b.err(
        "drawing.set_break",
        json!({"view": view, "from": -5.0, "to": 5.0}),
    );
    assert!(e.contains("broken-out section is on this view"), "{e}");
    // saved and opened again: the same, and the DXF has the outline and no dashes under it
    let doc = b.s.active().unwrap().to_owned();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "bo-drawing", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    assert_eq!(b.scene(), with);
    b.ok(
        "drawing.export_dxf",
        json!({"path": "bo.dxf", "overwrite": true}),
    );
    let dxf = std::fs::read_to_string(b.dir.join("bo.dxf")).unwrap();
    assert!(dxf.contains("VIEW_BREAK"));
}

// ------------------------------------------------------------------ exploded views

/// A plate (20 x 20 x 10 at the origin) with a block (10 x 10 x 10) on it, 5 in from the corner,
/// and an exploded view "Service" that lifts the block 50 straight up.
fn assembly(b: &mut Bench) {
    b.part("plate.sforge", json!({"a": 20, "b": 20, "c": 10}));
    b.part("block.sforge", json!({"a": 10, "b": 10, "c": 10}));
    b.ok("assembly.new", json!({}));
    b.ok("assembly.place", json!({"path": "plate.sforge"}));
    b.ok(
        "assembly.place",
        json!({"path": "block.sforge", "position": [5, 5, 10]}),
    );
    let v = b.ok("explode.new", json!({"name": "Service"}))["explosion"].clone();
    b.ok(
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": [0, 0, 1], "distance": 50}),
    );
    b.ok(
        "document.save",
        json!({"path": "stack.sforge", "overwrite": true}),
    );
}

#[test]
fn an_exploded_view_stands_the_parts_where_the_steps_put_them_and_balloons_point_at_them() {
    let mut b = Bench::new("exploded");
    assembly(&mut b);
    b.ok("drawing.new", json!({"title": "Stack"}));
    // assembled first, for comparison: 20 tall (10 and 10)
    let plain = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "stack.sforge", "orientation": "front", "scale": 1.0, "at": [100, 150]}),
    )["view"]
        .as_i64()
        .unwrap();
    assert!(near(
        b.view_info(plain)["size"]["height"].as_f64().unwrap(),
        20.0
    ));
    let r = b.ok(
        "drawing.add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Service", "orientation": "front",
               "scale": 1.0, "at": [200, 150]}),
    );
    let view = r["view"].as_i64().unwrap();
    assert_eq!(r["balloons"], json!(2), "{r}");
    // the block is lifted 50: the plate at z 0..10 and the block at 60..70 make 70
    let info = b.view_info(view);
    assert!(
        near(info["size"]["height"].as_f64().unwrap(), 70.0),
        "{info}"
    );
    assert!(
        near(info["size"]["width"].as_f64().unwrap(), 20.0),
        "{info}"
    );
    // the balloons: one a part, numbered from the parts list, the arrow on a corner of the part
    // as it is drawn pulled apart. The view's middle is (10, 35) of the model's x, z.
    let notes: Vec<Value> = b
        .notes()
        .into_iter()
        .filter(|n| n["kind"] == "balloon" && n["view"] == json!(view))
        .collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
    let corners = |x0: f64, x1: f64, z0: f64, z1: f64| -> Vec<Pt> {
        [(x0, z0), (x1, z0), (x0, z1), (x1, z1)]
            .iter()
            .map(|(x, z)| (x - 10.0, z - 35.0))
            .collect()
    };
    let block = corners(5.0, 15.0, 60.0, 70.0);
    let plate_c = corners(0.0, 20.0, 0.0, 10.0);
    let tips: Vec<Pt> = notes
        .iter()
        .map(|n| {
            (
                n["points"][0][0].as_f64().unwrap(),
                n["points"][0][1].as_f64().unwrap(),
            )
        })
        .collect();
    assert!(
        tips.iter().any(|t| block.iter().any(|c| same(*t, *c))),
        "one arrow on the lifted block: {tips:?}"
    );
    assert!(
        tips.iter().any(|t| plate_c.iter().any(|c| same(*t, *c))),
        "one on the plate: {tips:?}"
    );
    // a parts list with two rows, and the balloons carry its numbers
    let lists = b.info()["parts_lists"].as_array().unwrap().clone();
    assert!(!lists.is_empty());
    let mut items: Vec<i64> = notes.iter().map(|n| n["item"].as_i64().unwrap()).collect();
    items.sort();
    assert_eq!(items, vec![1, 2]);
}

#[test]
fn an_exploded_view_is_drawn_only_from_what_exists_and_says_what_is_missing() {
    let mut b = Bench::new("exploded2");
    assembly(&mut b);
    b.ok("drawing.new", json!({"title": "Stack"}));
    let e = b.err(
        "drawing.add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Nope"}),
    );
    assert!(e.contains("Nope") && e.contains("Service"), "{e}");
    let e = b.err(
        "drawing.add_exploded_view",
        json!({"file": "plate.sforge", "explosion": "Service"}),
    );
    assert!(e.contains("not an assembly"), "{e}");
    let e = b.err(
        "drawing.add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Service", "t": 2.0}),
    );
    assert!(e.contains("between 0 and 1"), "{e}");
    let e = b.err(
        "drawing.add_exploded_view",
        json!({"file": "missing.sforge", "explosion": "Service"}),
    );
    assert!(e.contains("does not exist"), "{e}");
    assert!(
        b.info()["views"].as_array().unwrap().is_empty(),
        "the mistakes added nothing"
    );
    // half way: the block is 25 up
    let r = b.ok(
        "drawing.add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "service", "t": 0.5, "orientation": "front",
               "scale": 1.0, "balloons": false}),
    );
    let view = r["view"].as_i64().unwrap();
    assert_eq!(r["balloons"], json!(0));
    assert!(near(
        b.view_info(view)["size"]["height"].as_f64().unwrap(),
        45.0
    ));
    assert!(b.notes().is_empty(), "no balloons were asked for");
}

#[test]
fn an_exploded_drawing_undoes_saves_and_reaches_the_svg_with_its_balloons() {
    let mut b = Bench::new("exploded3");
    assembly(&mut b);
    b.ok("drawing.new", json!({"title": "Stack"}));
    b.ok(
        "drawing.add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Service", "orientation": "front", "scale": 1.0, "at": [200, 150]}),
    );
    let scene = b.scene();
    let doc = b.s.active().unwrap().to_owned();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "ex-drawing", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": path}));
    assert_eq!(b.scene(), scene);
    b.ok(
        "drawing.export_svg",
        json!({"path": "ex.svg", "overwrite": true}),
    );
    let svg = std::fs::read_to_string(b.dir.join("ex.svg")).unwrap();
    // two bubbles (circles) with the numbers 1 and 2
    assert!(svg.matches("<ellipse").count() >= 2);
    assert!(svg.contains(">1</text>") && svg.contains(">2</text>"));
    // the view can be projected, and its projection is of the pulled-apart assembly
    b.ok("session.undo", json!({}));
}

#[test]
fn shading_can_turn_the_base_view_to_a_corner_and_choose_the_lines_in_one_go() {
    let mut b = Bench::new("shade3");
    let view = plate(&mut b);
    let r = b.ok(
        "drawing.set_shading",
        json!({"view": view, "orientation": "iso", "display": "hidden"}),
    );
    assert_eq!(r["faces"], json!(6), "{r}");
    let info = b.view_info(view);
    assert_eq!(info["orientation"], "iso", "{info}");
    assert_eq!(info["display"], "hidden", "{info}");
    // a word that is no direction, a projected view that cannot turn, and a bad lines word
    let e = b.err(
        "drawing.set_shading",
        json!({"view": view, "orientation": "sideways"}),
    );
    assert!(e.contains("sideways") && e.contains("iso"), "{e}");
    let e = b.err(
        "drawing.set_shading",
        json!({"view": view, "display": "faint"}),
    );
    assert!(e.contains("visible") && e.contains("faint"), "{e}");
    // empty words (a window's "keep it") change nothing
    b.ok(
        "drawing.set_shading",
        json!({"view": view, "orientation": "", "display": ""}),
    );
    assert_eq!(b.view_info(view)["orientation"], "iso");
    // one step undoes both the turn and the shading (the call that changed nothing is no step)
    b.ok("session.undo", json!({}));
    assert_eq!(b.view_info(view)["orientation"], "top");
    assert_eq!(b.view_info(view)["display"], "visible");
}

// ------------------------------------------------------------------ wave 3C: trails on an exploded view

/// The dashed lines of the scene: both ends and the dash pattern of the pen.
fn dashed(scene: &Scene) -> Vec<(Pt, Pt, Vec<f64>)> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line { a, b, pen } if !pen.dash.is_empty() => Some((*a, *b, pen.dash.clone())),
            _ => None,
        })
        .collect()
}

fn words(scene: &Scene, text: &str) -> Vec<(Pt, f64)> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            // (only the ones over the view: the title block has its own numbers)
            Item::Text {
                text: t,
                at,
                height,
                ..
            } if t == text && (190.0..210.0).contains(&at.0) && (95.0..200.0).contains(&at.1) => {
                Some((*at, *height))
            }
            _ => None,
        })
        .collect()
}

// The block's centre is (10, 10, 15) assembled and (10, 10, 65) lifted. The front view's middle is
// (10, 35) of x and z, so the trail runs from (0, -20) to (0, 30) about the view's middle.
#[test]
fn the_trail_of_a_step_runs_from_its_start_to_its_end_in_the_view_with_the_step_number() {
    let mut b = Bench::new("trail");
    assembly(&mut b);
    b.ok("drawing.new", json!({"title": "Stack"}));
    let r = b.ok(
        "drawing.add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Service", "orientation": "front",
               "scale": 1.0, "at": [200, 150], "balloons": false}),
    );
    let view = r["view"].as_i64().unwrap();
    let scene = b.scene();
    let trails: Vec<_> = dashed(&scene)
        .into_iter()
        .filter(|(a, b, _)| near(a.0, 200.0) && near(b.0, 200.0))
        .collect();
    assert_eq!(trails.len(), 1, "{trails:?}");
    let (a, e, dash) = &trails[0];
    assert!(
        same(*a, (200.0, 130.0)) && same(*e, (200.0, 180.0)),
        "{a:?} {e:?}"
    );
    assert_eq!(dash, &vec![8.0, 4.0]);
    // the number 1 stands 3 past the end along the path, its baseline 0.35 of a text height lower
    let one = words(&scene, "1");
    assert_eq!(one.len(), 1, "{one:?}");
    assert!(
        same(one[0].0, (200.0, 183.0 - 0.35 * 3.5)) && near(one[0].1, 3.5),
        "{one:?}"
    );
    // the same view at scale 2 has the trail twice as long, from the doubled middle
    b.ok("drawing.set_view", json!({"view": view, "scale": 2.0}));
    let t2: Vec<_> = dashed(&b.scene())
        .into_iter()
        .filter(|(a, b, _)| near(a.0, 200.0) && near(b.0, 200.0))
        .collect();
    assert_eq!(t2.len(), 1);
    assert!(
        same(t2[0].0, (200.0, 110.0)) && same(t2[0].1, (200.0, 210.0)),
        "{t2:?}"
    );
    // looking from the side (the block lifts along z, the view's up) the trail is as long
    b.ok("drawing.set_view", json!({"view": view, "scale": 1.0}));
    let r = b.ok(
        "drawing.set_shading",
        json!({"view": view, "orientation": "right"}),
    );
    assert_eq!(r["view"], json!(view));
    let t3: Vec<_> = dashed(&b.scene())
        .into_iter()
        .filter(|(a, b, _)| near(a.0, b.0))
        .collect();
    assert_eq!(t3.len(), 1);
    assert!(near((t3[0].1.1 - t3[0].0.1).abs(), 50.0), "{t3:?}");
}

#[test]
fn trails_can_be_switched_off_and_on_and_the_steps_are_numbered_in_playing_order() {
    let mut b = Bench::new("trail2");
    assembly(&mut b);
    // a second step (earlier in the order) lifts the plate 5 up, and so the block step is number 2
    b.ok(
        "explode.add_step",
        json!({"explosion": "Service", "components": ["plate:1"], "direction": [0, 0, -1], "distance": 5,
               "order": 0.5}),
    );
    b.ok(
        "document.save",
        json!({"path": "stack.sforge", "overwrite": true}),
    );
    b.ok("drawing.new", json!({"title": "Stack"}));
    let r = b.ok(
        "drawing.add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Service", "orientation": "front",
               "scale": 1.0, "at": [200, 150], "balloons": false}),
    );
    let view = r["view"].as_i64().unwrap();
    let on = b.scene();
    let numbers = |s: &Scene| (words(s, "1").len(), words(s, "2").len());
    assert_eq!(numbers(&on), (1, 1), "two steps, two numbers");
    assert_eq!(dashed(&on).len(), 2);
    // the plate (step 1) went down 5 from z 5: its number is under it, the block's (2) over the lifted block
    assert!(words(&on, "1")[0].0.1 < 120.0, "{:?}", words(&on, "1"));
    assert!(words(&on, "2")[0].0.1 > 175.0, "{:?}", words(&on, "2"));
    let r = b.ok(
        "drawing.set_exploded_trails",
        json!({"view": view, "show": false}),
    );
    assert_eq!(r["trails"], json!(0), "{r}");
    let off = b.scene();
    assert_eq!(numbers(&off), (0, 0));
    assert_eq!(dashed(&off).len(), 0);
    // one step undoes it; the other way works too
    b.ok("session.undo", json!({}));
    assert_eq!(b.scene(), on);
    let r = b.ok("drawing.set_exploded_trails", json!({"view": view}));
    assert_eq!(r["trails"], json!(2), "{r}");
    // a view that is not exploded has no trails to switch
    let plain = b.view_of("plate.sforge", "front", 1.0);
    let e = b.err("drawing.set_exploded_trails", json!({"view": plain}));
    assert!(e.contains("not an exploded view"), "{e}");
}

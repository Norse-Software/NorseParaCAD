#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pictures asked for through the commands, decoded and measured.

mod common;

use base64::Engine as _;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    assert_eq!(r.call(&mut s, "part.new", json!({})).0["ok"], json!(true));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

struct Pic {
    w: u32,
    h: u32,
    rgb: Vec<u8>,
}

impl Pic {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.w + x) * 3) as usize;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    /// Pixels that are not the plain background of their row.
    fn drawn(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        (0..self.h)
            .flat_map(move |y| (0..self.w).map(move |x| (x, y)))
            .filter(move |&(x, y)| self.at(x, y) != self.at(0, y))
    }

    /// Width and height of the box round what is drawn.
    fn extent(&self) -> (u32, u32) {
        let pts: Vec<(u32, u32)> = self.drawn().collect();
        let xs = pts.iter().map(|p| p.0);
        let ys = pts.iter().map(|p| p.1);
        (
            xs.clone().max().unwrap() - xs.min().unwrap() + 1,
            ys.clone().max().unwrap() - ys.min().unwrap() + 1,
        )
    }

    fn count(&self, f: impl Fn([u8; 3]) -> bool) -> usize {
        (0..self.h)
            .flat_map(|y| (0..self.w).map(move |x| (x, y)))
            .filter(|&(x, y)| f(self.at(x, y)))
            .count()
    }
}

fn decode_png(bytes: &[u8]) -> Pic {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    Pic {
        w: info.width,
        h: info.height,
        rgb: buf,
    }
}

fn picture(v: &Value) -> Pic {
    let img = &ok(v)["image"];
    assert_eq!(img["mime"], "image/png");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(img["data_base64"].as_str().unwrap())
        .unwrap();
    let pic = decode_png(&bytes);
    assert_eq!(
        (u64::from(pic.w), u64::from(pic.h)),
        (
            img["width"].as_u64().unwrap(),
            img["height"].as_u64().unwrap()
        )
    );
    pic
}

fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
}

fn near_ratio(got: f64, want: f64, tol: f64) -> bool {
    (got - want).abs() / want < tol
}

// ------------------------------------------------------------------ the part

#[test]
fn a_box_is_drawn_with_the_proportions_each_view_gives_it() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // 40 x 30 x 20 mm; each standard view shows two of the sides, and the picture of a
    // parallel view has those proportions
    for (view, w, h) in [
        ("top", 40.0, 30.0),
        ("front", 40.0, 20.0),
        ("right", 30.0, 20.0),
        ("left", 30.0, 20.0),
        ("back", 40.0, 20.0),
        ("bottom", 40.0, 30.0),
    ] {
        let pic = picture(&run(
            &r,
            &mut s,
            "view.render",
            json!({"view": view, "axes": false}),
        ));
        assert_eq!((pic.w, pic.h), (800, 600));
        let (pw, ph) = pic.extent();
        assert!(
            near_ratio(f64::from(pw) / f64::from(ph), w / h, 0.03),
            "{view}: {pw} x {ph}"
        );
    }
}

#[test]
fn the_default_view_is_a_corner_view_with_the_model_inside_the_picture() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let res = run(&r, &mut s, "view.render", json!({}));
    let info = ok(&res);
    assert_eq!(info["view"], "iso");
    assert_eq!(info["projection"], "orthographic");
    assert_eq!(info["bodies_drawn"], json!(["Solid1"]));
    assert!(info["triangles"].as_u64().unwrap() >= 12);
    assert!((info["bounds"]["max"][0].as_f64().unwrap() - 40.0).abs() < 1e-3);
    let pic = picture(&res);
    let (pw, ph) = pic.extent();
    assert!(pw < pic.w && ph < pic.h, "not touching the edges");
    assert!(
        pw > pic.w / 3 && ph > pic.h / 3,
        "and not small in a corner: {pw} x {ph}"
    );
    // the edges are drawn dark and the sides come in different shades
    assert!(
        pic.count(|p| p[0] < 70 && p[1] < 70 && p[2] < 80) > 100,
        "edges"
    );
    let mut shades: Vec<[u8; 3]> = Vec::new();
    for (x, y) in pic.drawn() {
        let p = pic.at(x, y);
        if p.iter().all(|c| *c > 90) && !shades.contains(&p) {
            shades.push(p);
        }
    }
    assert!(shades.len() >= 3, "{} shades", shades.len());
}

#[test]
fn a_view_from_angles_is_the_standard_view_when_the_angles_are_the_same() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let front = run(&r, &mut s, "view.render", json!({"view": "front"}));
    let by_angle = run(
        &r,
        &mut s,
        "view.render",
        json!({"azimuth_deg": 0, "elevation_deg": 0}),
    );
    assert_eq!(picture(&front).rgb, picture(&by_angle).rgb);
    assert_eq!(ok(&by_angle)["view"], "custom");
    let right = run(&r, &mut s, "view.render", json!({"view": "right"}));
    let by_angle = run(
        &r,
        &mut s,
        "view.render",
        json!({"azimuth_deg": 90, "elevation_deg": 0}),
    );
    assert_eq!(picture(&right).rgb, picture(&by_angle).rgb);
    let top = run(&r, &mut s, "view.render", json!({"view": "top"}));
    let by_angle = run(
        &r,
        &mut s,
        "view.render",
        json!({"azimuth_deg": 0, "elevation_deg": 90}),
    );
    let (a, b) = (picture(&top), picture(&by_angle));
    // from straight above the way up on the picture is the Y axis either way
    assert_eq!(a.extent(), b.extent());
}

#[test]
fn nonsense_views_are_refused_with_what_is_wrong() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    for (args, why) in [
        (json!({"azimuth_deg": 30}), "one angle"),
        (json!({"elevation_deg": 30}), "the other angle"),
        (
            json!({"azimuth_deg": 0, "elevation_deg": 120}),
            "past straight up",
        ),
        (json!({"width": 0}), "no width"),
        (json!({"height": 0}), "no height"),
        (json!({"width": 5000}), "too wide"),
        (json!({"view": "sideways"}), "unknown view"),
        (json!({"colour": "red"}), "unknown field"),
        (
            json!({"section": {"axis": "w", "position": 1}}),
            "unknown axis",
        ),
    ] {
        assert_eq!(
            code(&run(&r, &mut s, "view.render", args)),
            "invalid_input",
            "{why}"
        );
    }
}

#[test]
fn perspective_and_parallel_views_differ_and_bodies_can_be_chosen() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 8, "operation": "new", "origin": [80, 15, 10]}),
    ));
    let both = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "front", "axes": false}),
    ));
    let one = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "front", "axes": false, "bodies": ["Solid1"]}),
    ));
    let (bw, _) = both.extent();
    let (ow, _) = one.extent();
    // 40 mm of box against 40 + 40 + 16 mm of both bodies in a picture that fits whatever it holds
    assert!(
        near_ratio(f64::from(bw) / f64::from(ow), 1.0, 0.03),
        "a picture is framed to its contents: {bw} {ow}"
    );
    let named = ok(&run(
        &r,
        &mut s,
        "view.render",
        json!({"bodies": ["Solid2"]}),
    ))
    .clone();
    assert_eq!(named["bodies_drawn"], json!(["Solid2"]));
    assert_eq!(
        code(&run(&r, &mut s, "view.render", json!({"bodies": ["Nope"]}))),
        "unknown_body"
    );

    let par = picture(&run(&r, &mut s, "view.render", json!({})));
    let per = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"perspective": true}),
    ));
    assert_ne!(par.rgb, per.rgb);
    assert_eq!(
        ok(&run(
            &r,
            &mut s,
            "view.render",
            json!({"perspective": true})
        ))["projection"],
        "perspective"
    );
}

#[test]
fn a_section_cuts_the_part_open() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 20}),
    ));
    let whole = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "front", "axes": false, "width": 600, "height": 600}),
    ));
    // everything with x above 0 is cut away, so half the sphere's width remains
    let half = run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "front", "axes": false, "section": {"axis": "x", "position": 0}}),
    );
    let half_pic = picture(&half);
    assert_eq!(ok(&half)["section"]["axis"], "x");
    let (w_whole, _) = whole.extent();
    let (w_half, h_half) = half_pic.extent();
    assert!(
        near_ratio(f64::from(w_half) / f64::from(h_half), 0.5, 0.05),
        "{w_half} x {h_half}"
    );
    assert!(w_half < w_whole);
    // the other half, from the other side
    let other = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "front", "axes": false, "section": {"axis": "x", "position": 0, "keep": "above"}}),
    ));
    let (ow, oh) = other.extent();
    assert!(near_ratio(f64::from(ow) / f64::from(oh), 0.5, 0.05));
    // looking into the cut: the flat face is lit as a flat surface, not as the round one
    let into = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "right", "axes": false, "section": {"axis": "x", "position": 0}}),
    ));
    let centre = into.at(into.w / 2, into.h / 2);
    let off_centre = into.at(into.w / 2 + into.w / 8, into.h / 2);
    assert_eq!(centre, off_centre, "a flat face has one shade");
    // cutting away everything leaves nothing to draw
    let none = run(
        &r,
        &mut s,
        "view.render",
        json!({"section": {"axis": "x", "position": -100}}),
    );
    assert_eq!(code(&none), "nothing_to_draw");
}

#[test]
fn sketches_are_shown_when_there_is_nothing_else_or_when_asked() {
    let (r, mut s) = setup();
    assert_eq!(
        code(&run(&r, &mut s, "view.render", json!({}))),
        "nothing_to_draw"
    );
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 10}),
    ));
    let alone = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "top", "axes": false}),
    ));
    let blue = |p: [u8; 3]| p[2] > 180 && p[0] < 90 && p[1] < 150;
    assert!(
        alone.count(blue) > 100,
        "a sketch on its own is drawn: {}",
        alone.count(blue)
    );
    // with a body, sketches are left out unless asked for
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 30, "b": 30, "c": 5, "origin": [-15, -15, -10]}),
    ));
    let without = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "top", "axes": false}),
    ));
    let with = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "top", "axes": false, "sketches": true}),
    ));
    assert_eq!(without.count(blue), 0);
    assert!(with.count(blue) > 100);
    // a suppressed sketch is not drawn
    ok(&run(&r, &mut s, "feature.suppress", json!({"feature": sk})));
    let hidden = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "top", "axes": false, "sketches": true}),
    ));
    assert_eq!(hidden.count(blue), 0);
}

#[test]
fn the_axes_are_drawn_in_red_green_and_blue_from_the_origin() {
    let (r, mut s) = setup();
    // a box standing clear of the origin, so the axes are not hidden along its edges
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20, "origin": [15, 15, 15]}),
    ));
    let with = picture(&run(&r, &mut s, "view.render", json!({"view": "iso"})));
    let without = picture(&run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "iso", "axes": false}),
    ));
    let red = |p: [u8; 3]| p[0] > 190 && p[1] < 90 && p[2] < 90;
    let green = |p: [u8; 3]| p[1] > 140 && p[0] < 90 && p[2] < 110;
    let blue = |p: [u8; 3]| p[2] > 190 && p[0] < 90 && p[1] < 120;
    for (name, f) in [
        ("red", &red as &dyn Fn([u8; 3]) -> bool),
        ("green", &green),
        ("blue", &blue),
    ] {
        assert!(with.count(f) > 40, "{name} axis: {}", with.count(f));
        assert_eq!(without.count(f), 0, "{name} axis is off");
    }
}

#[test]
fn the_same_request_gives_the_same_picture() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let a = run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "iso", "width": 300, "height": 200}),
    );
    let b = run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "iso", "width": 300, "height": 200}),
    );
    assert_eq!(a, b);
    // and a changed part gives a changed picture
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"c": 40}}),
    ));
    let c = run(
        &r,
        &mut s,
        "view.render",
        json!({"view": "iso", "width": 300, "height": 200}),
    );
    assert_ne!(picture(&a).rgb, picture(&c).rgb);
}

#[test]
fn a_picture_can_be_saved_inside_the_project_folder_only() {
    let dir = std::env::temp_dir().join(format!("sf-view-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (r, mut s) = setup();
    s.project_dir = Some(dir.clone());
    block(&r, &mut s);
    let saved = run(
        &r,
        &mut s,
        "view.save_image",
        json!({"path": "box", "width": 320, "height": 240}),
    );
    let path = dir.join("box.png");
    assert_eq!(ok(&saved)["path"], path.display().to_string());
    assert!(
        ok(&saved)["image"].get("data_base64").is_none(),
        "the picture is in the file, not in the answer"
    );
    let on_disk = decode_png(&std::fs::read(&path).unwrap());
    assert_eq!((on_disk.w, on_disk.h), (320, 240));
    assert_eq!(
        code(&run(&r, &mut s, "view.save_image", json!({"path": "box"}))),
        "file_exists"
    );
    ok(&run(
        &r,
        &mut s,
        "view.save_image",
        json!({"path": "box.png", "overwrite": true}),
    ));
    for out in ["../escape", "/tmp/escape-from-view", "a/../../escape"] {
        assert_eq!(
            code(&run(&r, &mut s, "view.save_image", json!({"path": out}))),
            "outside_project",
            "{out}"
        );
    }
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "view.save_image",
            json!({"path": "nofolder/x"})
        )),
        "file_error"
    );
    let list = ok(&run(&r, &mut s, "commands.list", json!({"module": "view"}))).clone();
    let find = |n: &str| {
        list["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()
            .clone()
    };
    assert_eq!(find("view.save_image")["writes_files"], json!(true));
    assert_eq!(find("view.render")["writes_files"], json!(false));
    assert_eq!(find("view.render")["kind"], "read");
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ the sketch

fn rectangle_sketch(r: &CommandRegistry, s: &mut Session, plane: &str) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": plane})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    ));
    sk
}

#[test]
fn a_sketch_is_drawn_square_on_with_its_numbers() {
    let (r, mut s) = setup();
    let sk = rectangle_sketch(&r, &mut s, "XY");
    let res = run(&r, &mut s, "sketch.render", json!({"sketch": sk}));
    let info = ok(&res);
    assert_eq!(info["grid_mm"], json!(5.0));
    assert_eq!(info["closed_regions"], json!(1));
    assert!(
        info["legend"]["orange number"]
            .as_str()
            .unwrap()
            .contains("regions")
    );
    let pic = picture(&res);
    // the lines are blue, the rectangle twice as wide as tall
    let blue = |p: [u8; 3]| p[2] > 180 && p[0] < 100 && p[1] < 150;
    let pts: Vec<(u32, u32)> = (0..pic.h)
        .flat_map(|y| (0..pic.w).map(move |x| (x, y)))
        .filter(|&(x, y)| blue(pic.at(x, y)))
        .collect();
    let (x0, x1) = (
        pts.iter().map(|p| p.0).min().unwrap(),
        pts.iter().map(|p| p.0).max().unwrap(),
    );
    let (y0, y1) = (
        pts.iter().map(|p| p.1).min().unwrap(),
        pts.iter().map(|p| p.1).max().unwrap(),
    );
    // the point numbers are blue as well, so measure the long horizontal runs of the sides
    let _ = (x0, x1, y0, y1);
    let run_len = |y: u32| (0..pic.w).filter(|&x| blue(pic.at(x, y))).count();
    let longest_row = (0..pic.h).map(run_len).max().unwrap();
    let longest_col = (0..pic.w)
        .map(|x| (0..pic.h).filter(|&y| blue(pic.at(x, y))).count())
        .max()
        .unwrap();
    assert!(
        near_ratio(longest_row as f64 / longest_col as f64, 2.0, 0.08),
        "{longest_row} x {longest_col}"
    );
    // axes: red along X through the origin, green up Y
    assert!(pic.count(|p| p[0] > 190 && p[1] < 90 && p[2] < 90) > 50);
    assert!(pic.count(|p| p[1] > 140 && p[0] < 90 && p[2] < 110) > 30);
}

#[test]
fn numbers_regions_and_the_grid_can_each_be_turned_off() {
    let (r, mut s) = setup();
    let sk = rectangle_sketch(&r, &mut s, "XY");
    let point_number = |p: [u8; 3]| p == [30, 60, 200];
    let curve_number = |p: [u8; 3]| p == [10, 110, 50];
    let region_number = |p: [u8; 3]| p == [230, 110, 0];
    let grid_line = |p: [u8; 3]| p[0] == p[1] - 4 && p[0] > 190 && p[0] < 225;
    let all = picture(&run(&r, &mut s, "sketch.render", json!({"sketch": sk})));
    assert!(all.count(point_number) > 10, "point numbers");
    assert!(all.count(curve_number) > 10, "line numbers");
    assert!(all.count(region_number) > 5, "region number");
    let no_labels = picture(&run(
        &r,
        &mut s,
        "sketch.render",
        json!({"sketch": sk, "labels": false}),
    ));
    assert_eq!(
        (no_labels.count(point_number), no_labels.count(curve_number)),
        (0, 0)
    );
    assert!(
        no_labels.count(region_number) > 5,
        "the region number stays"
    );
    let no_regions = picture(&run(
        &r,
        &mut s,
        "sketch.render",
        json!({"sketch": sk, "regions": false}),
    ));
    assert_eq!(no_regions.count(region_number), 0);
    assert!(no_regions.count(point_number) > 10);
    let no_grid = picture(&run(
        &r,
        &mut s,
        "sketch.render",
        json!({"sketch": sk, "grid": false}),
    ));
    assert!(
        all.count(grid_line) > no_grid.count(grid_line) + 200,
        "{} against {}",
        all.count(grid_line),
        no_grid.count(grid_line)
    );
}

#[test]
fn the_numbers_in_the_picture_are_the_ones_the_commands_take() {
    let (r, mut s) = setup();
    let sk = rectangle_sketch(&r, &mut s, "XY");
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    // ids are shared by points, curves and constraints, and never repeat; the picture
    // writes a number only for points and curves, and they are all in the answer
    let mut shown: Vec<u64> = info["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["origin"] != json!(true))
        .map(|p| p["id"].as_u64().unwrap())
        .collect();
    shown.extend(
        info["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_u64().unwrap()),
    );
    let mut sorted = shown.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        shown.len(),
        "no number is used for two things"
    );
    assert_eq!(shown.len(), 8, "four corners and four sides");
}

#[test]
fn the_grid_gets_finer_for_smaller_sketches_and_coarser_for_larger() {
    let (r, mut s) = setup();
    let step = |s: &mut Session, size: f64| {
        let sk = ok(&run(&r, s, "sketch.new", json!({})))["sketch"]
            .as_i64()
            .unwrap();
        ok(&run(
            &r,
            s,
            "sketch.add_rectangle",
            json!({"sketch": sk, "corner1": [0, 0], "corner2": [size, size / 2.0]}),
        ));
        ok(&run(&r, s, "sketch.render", json!({"sketch": sk})))["grid_mm"]
            .as_f64()
            .unwrap()
    };
    assert_eq!(step(&mut s, 0.7), 0.1);
    assert_eq!(step(&mut s, 8.0), 1.0);
    assert_eq!(step(&mut s, 40.0), 5.0);
    assert_eq!(step(&mut s, 160.0), 20.0);
    assert_eq!(step(&mut s, 3000.0), 500.0);
}

#[test]
fn a_sketch_on_another_plane_is_drawn_the_same_way_up() {
    let (r, mut s) = setup();
    let flat = rectangle_sketch(&r, &mut s, "XY");
    let upright = rectangle_sketch(&r, &mut s, "XZ");
    let a = picture(&run(&r, &mut s, "sketch.render", json!({"sketch": flat})));
    let b = picture(&run(
        &r,
        &mut s,
        "sketch.render",
        json!({"sketch": upright}),
    ));
    assert_eq!(
        a.rgb, b.rgb,
        "the picture is of the sketch, not of where it stands"
    );
}

#[test]
fn a_sketch_that_cannot_be_drawn_says_why() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    assert_eq!(
        code(&run(&r, &mut s, "sketch.render", json!({"sketch": 1}))),
        "not_a_sketch"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.render",
            json!({"sketch": "Ghost"})
        )),
        "unknown_feature"
    );
    let sk = rectangle_sketch(&r, &mut s, "XY");
    ok(&run(&r, &mut s, "feature.suppress", json!({"feature": sk})));
    assert_eq!(
        code(&run(&r, &mut s, "sketch.render", json!({"sketch": sk}))),
        "not_built"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.render",
            json!({"sketch": sk, "width": 0})
        )),
        "not_built"
    );
}

#[test]
fn an_empty_sketch_is_drawn_as_a_grid_with_its_axes() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    let res = run(&r, &mut s, "sketch.render", json!({"sketch": sk}));
    assert_eq!(ok(&res)["closed_regions"], json!(0));
    let pic = picture(&res);
    assert!(
        pic.count(|p| p[0] > 190 && p[1] < 90 && p[2] < 90) > 50,
        "the axes are there"
    );
}

#[test]
fn a_lines_number_is_halfway_along_it_and_not_on_an_end_point() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 0], "to": [40, 0]}),
    ));
    let pic = picture(&run(
        &r,
        &mut s,
        "sketch.render",
        json!({"sketch": sk, "regions": false, "grid": false}),
    ));
    let centroid = |f: &dyn Fn([u8; 3]) -> bool| {
        let pts: Vec<(u32, u32)> = (0..pic.h)
            .flat_map(|y| (0..pic.w).map(move |x| (x, y)))
            .filter(|&(x, y)| f(pic.at(x, y)))
            .collect();
        (
            pts.iter().map(|p| f64::from(p.0)).sum::<f64>() / pts.len() as f64,
            pts.len(),
        )
    };
    let (line_x, n) = centroid(&|p| p == [10, 110, 50]);
    assert!(n > 5, "the number is drawn");
    // the two end points are the dark dots, at the two ends of the line
    let dots: Vec<u32> = (0..pic.h)
        .flat_map(|y| (0..pic.w).map(move |x| (x, y)))
        .filter(|&(x, y)| pic.at(x, y) == [30, 34, 44] || pic.at(x, y) == [40, 160, 60])
        .map(|p| p.0)
        .collect();
    let (left, right) = (
        f64::from(*dots.iter().min().unwrap()),
        f64::from(*dots.iter().max().unwrap()),
    );
    let middle = (left + right) / 2.0;
    assert!(
        (line_x - middle).abs() < 0.12 * (right - left),
        "the number at {line_x}, the middle at {middle}"
    );
}

#[test]
fn only_parts_can_be_drawn() {
    let (r, mut s) = setup();
    s.add_document(
        sf_core::model::Document::new(sf_core::model::DocKind::Assembly),
        None,
    );
    for (name, args) in [
        ("view.render", json!({})),
        ("sketch.render", json!({"sketch": 1})),
        ("view.save_image", json!({"path": "x"})),
    ] {
        assert_eq!(code(&run(&r, &mut s, name, args)), "not_a_part", "{name}");
    }
}

#[test]
fn the_origin_fixed_points_and_construction_lines_each_have_their_colour() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [10, 10], "fixed": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [20, 5]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 20], "to": [30, 20], "construction": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 25], "to": [30, 25]}),
    ));
    let pic = picture(&run(
        &r,
        &mut s,
        "sketch.render",
        json!({"sketch": sk, "regions": false, "grid": false}),
    ));
    let n = |c: [u8; 3]| pic.count(|p| p == c);
    assert!(n([40, 160, 60]) > 10, "the origin is green");
    assert!(n([200, 30, 30]) > 10, "a fixed point is red");
    assert!(n([30, 34, 44]) > 10, "a free point is dark");
    assert!(n([120, 134, 160]) > 100, "construction geometry is grey");
    assert!(n([20, 100, 230]) > 100, "real geometry is blue");
}

// ------------------------------------------------------------------ numbers on faces and edges

fn near_colour(p: [u8; 3], want: [u8; 3]) -> bool {
    p.iter()
        .zip(want)
        .map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
        .sum::<i32>()
        < 30 * 30
}

const FACE_ORANGE: [u8; 3] = [180, 70, 0];
const EDGE_BLUE: [u8; 3] = [0, 90, 160];

fn orange(p: &Pic) -> usize {
    p.count(|c| near_colour(c, FACE_ORANGE))
}

fn blue(p: &Pic) -> usize {
    p.count(|c| near_colour(c, EDGE_BLUE))
}

fn render(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    run(r, s, "view.render", args)
}

#[test]
fn numbers_are_only_drawn_when_asked_for() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let plain = picture(&render(&r, &mut s, json!({"axes": false})));
    assert_eq!((orange(&plain), blue(&plain)), (0, 0));
    let v = render(&r, &mut s, json!({"axes": false, "label_faces": {}}));
    assert!(orange(&picture(&v)) > 0);
    assert_eq!(blue(&picture(&v)), 0);
    assert_eq!(
        ok(&v)["numbered"]["faces"],
        json!([0, 1, 2, 3, 4, 5]),
        "{v}"
    );
    let v = render(&r, &mut s, json!({"axes": false, "label_edges": {}}));
    assert!(blue(&picture(&v)) > 0);
    assert_eq!(orange(&picture(&v)), 0);
    assert_eq!(ok(&v)["numbered"]["edges"].as_array().unwrap().len(), 12);
}

#[test]
fn a_number_is_left_out_when_its_face_is_on_the_far_side() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let top_from_above = orange(&picture(&render(
        &r,
        &mut s,
        json!({"view": "top", "axes": false, "label_faces": {"facing": "top"}}),
    )));
    let top_from_below = orange(&picture(&render(
        &r,
        &mut s,
        json!({"view": "bottom", "axes": false, "label_faces": {"facing": "top"}}),
    )));
    let bottom_from_below = orange(&picture(&render(
        &r,
        &mut s,
        json!({"view": "bottom", "axes": false, "label_faces": {"facing": "bottom"}}),
    )));
    assert!(top_from_above > 0, "the top face is seen from above");
    assert_eq!(top_from_below, 0, "and hidden from below");
    assert!(bottom_from_below > 0);
    // all six asked for from above: the one that is seen
    let all_from_above = orange(&picture(&render(
        &r,
        &mut s,
        json!({"view": "top", "axes": false, "label_faces": {}}),
    )));
    assert_eq!(all_from_above, top_from_above);
    // from a corner three are seen, so more ink than from straight above
    let iso = orange(&picture(&render(
        &r,
        &mut s,
        json!({"axes": false, "label_faces": {}}),
    )));
    assert!(iso > all_from_above, "{iso} {all_from_above}");
}

#[test]
fn a_description_chooses_which_faces_and_edges_get_numbers() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let all = render(&r, &mut s, json!({"label_faces": {}}));
    let some = render(&r, &mut s, json!({"label_faces": {"facing": "top"}}));
    let top = ok(&run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"facing": "top"}}),
    ))["faces"][0]["index"]
        .clone();
    assert_eq!(ok(&some)["numbered"]["faces"], json!([top]));
    assert!(orange(&picture(&some)) < orange(&picture(&all)));
    // edges along X only: four of the box's twelve
    let v = render(&r, &mut s, json!({"label_edges": {"direction": "x"}}));
    let along_x = ok(&run(
        &r,
        &mut s,
        "model.edges",
        json!({"where": {"direction": "x"}}),
    ))["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["index"].clone())
        .collect::<Vec<_>>();
    assert_eq!(along_x.len(), 4);
    assert_eq!(ok(&v)["numbered"]["edges"], json!(along_x));
    // nothing fits: nothing is numbered, and it is not an error
    let none = render(&r, &mut s, json!({"label_faces": {"area_min": 1.0e9}}));
    assert_eq!(ok(&none)["numbered"]["faces"], json!([]));
}

#[test]
fn the_numbers_of_bodies_that_are_not_drawn_are_left_out() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 8, "operation": "new", "origin": [80, 15, 10]}),
    ));
    let both = render(&r, &mut s, json!({"label_faces": {}, "label_edges": {}}));
    assert_eq!(ok(&both)["numbered"]["faces"].as_array().unwrap().len(), 7);
    let one = render(
        &r,
        &mut s,
        json!({"label_faces": {}, "label_edges": {}, "bodies": ["Solid2"]}),
    );
    let faces = ok(&one)["numbered"]["faces"].clone();
    // the sphere's face comes after the box's six
    assert_eq!(faces, json!([6]), "{one}");
    let box_only = render(
        &r,
        &mut s,
        json!({"label_faces": {}, "label_edges": {}, "bodies": ["Solid1"]}),
    );
    assert_eq!(
        ok(&box_only)["numbered"]["faces"],
        json!([0, 1, 2, 3, 4, 5])
    );
    let edges = ok(&box_only)["numbered"]["edges"].as_array().unwrap().len();
    assert_eq!(edges, 12);
}

#[test]
fn numbers_and_a_section_cannot_be_asked_for_together_and_a_saved_picture_has_them() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    assert_eq!(
        code(&render(
            &r,
            &mut s,
            json!({"label_faces": {}, "section": {"axis": "x", "position": 10.0}}),
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&render(&r, &mut s, json!({"label_faces": {"bogus": 1}}))),
        "invalid_input"
    );
    // the saved picture is drawn the same way
    let dir = std::env::temp_dir().join(format!("sf-view-numbers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    ok(&run(
        &r,
        &mut s,
        "view.save_image",
        json!({"path": "numbers", "label_faces": {}}),
    ));
    let on_disk = decode_png(&std::fs::read(dir.join("numbers.png")).unwrap());
    assert!(orange(&on_disk) > 0);
}

#[test]
fn a_number_sits_on_its_face_even_when_the_centre_of_the_face_is_a_hole() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // a hole of radius 6 through the middle of the 40 x 30 x 20 box
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 6, "b": 40, "operation": "cut", "origin": [20, 15, -10]}),
    ));
    let v = render(
        &r,
        &mut s,
        json!({"view": "top", "label_faces": {"facing": "top"}}),
    );
    let at = &ok(&v)["numbered"]["face_points"][0];
    let (x, y, z) = (
        at[0].as_f64().unwrap(),
        at[1].as_f64().unwrap(),
        at[2].as_f64().unwrap(),
    );
    assert!(common::near(z, 20.0), "on the top face: {at}");
    assert!(
        (0.0..=40.0).contains(&x) && (0.0..=30.0).contains(&y),
        "{at}"
    );
    assert!((x - 20.0).hypot(y - 15.0) > 6.0, "not in the hole: {at}");
}

#[test]
fn an_edge_number_is_halfway_along_the_edge_and_hidden_with_it() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = render(
        &r,
        &mut s,
        json!({"view": "top", "label_edges": {"direction": "x", "at": {"axis": "z", "value": 0.0}, "near": [20, 0, 0], "within": 1.0}}),
    );
    let p = &ok(&v)["numbered"]["edge_points"];
    assert_eq!(p.as_array().unwrap().len(), 1, "{v}");
    assert!(common::near(p[0][0].as_f64().unwrap(), 20.0), "{p}");
    assert!(common::near(p[0][1].as_f64().unwrap(), 0.0), "{p}");
    // the bottom edges are under the box when seen from above, and the top ones when seen from below
    let at_top = json!({"direction": "x", "at": {"axis": "z", "value": 20.0}});
    let seen = blue(&picture(&render(
        &r,
        &mut s,
        json!({"view": "top", "axes": false, "label_edges": at_top}),
    )));
    let hidden = blue(&picture(&render(
        &r,
        &mut s,
        json!({"view": "bottom", "axes": false, "label_edges": at_top}),
    )));
    assert!(seen > 0);
    assert_eq!(hidden, 0);
}

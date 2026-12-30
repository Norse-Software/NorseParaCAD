#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Hatching with a pattern, angle and spacing of the person's choosing, a fill of its own per cut
//! region, the display of hidden and tangent edges per view, and the cosmetic thread of a shaft.
//!
//! The expected numbers are worked out here, not read from the code under test: the angle of a
//! hatch line is read back with atan2 from its two ends, the spacing is the distance between
//! neighbouring parallel lines measured square to them, the area a run of lines covers is the sum
//! of their lengths times the spacing, and the thin line of an external metric thread lies at the
//! minor diameter of the basic profile, d - 2 * (5/8) * H with H = (sqrt 3 / 2) * P.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::viewstyle::{adjusted, dot_points, pattern, regions};
use sf_drawing::{Item, Scene, hatch_lines};

type P = (f64, f64);

fn square(s: f64, c: P) -> Vec<P> {
    vec![
        (c.0 - s / 2.0, c.1 - s / 2.0),
        (c.0 + s / 2.0, c.1 - s / 2.0),
        (c.0 + s / 2.0, c.1 + s / 2.0),
        (c.0 - s / 2.0, c.1 + s / 2.0),
    ]
}

/// The direction of a line in degrees, folded into [0, 180).
fn angle_of(a: P, b: P) -> f64 {
    let d = (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
    let r = d.rem_euclid(180.0);
    if (r - 180.0).abs() < 1e-9 { 0.0 } else { r }
}

fn same_angle(a: f64, b: f64) -> bool {
    let d = (a - b).rem_euclid(180.0);
    d < 1e-6 || (180.0 - d) < 1e-6
}

/// For the lines at `angle`: their distances from the origin measured square to them, sorted and
/// without repeats (a line split by a hole is one line).
fn offsets(lines: &[(P, P)], angle: f64) -> Vec<f64> {
    let t = angle.to_radians();
    let mut o: Vec<f64> = lines
        .iter()
        .filter(|(a, b)| same_angle(angle_of(*a, *b), angle))
        .map(|(a, _)| -t.sin() * a.0 + t.cos() * a.1)
        .collect();
    o.sort_by(f64::total_cmp);
    o.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    o
}

fn gaps(o: &[f64]) -> Vec<f64> {
    o.windows(2).map(|w| w[1] - w[0]).collect()
}

#[test]
fn hatch_lines_lie_at_the_angle_and_spacing_asked_for() {
    // (pattern, its spacing as the tables give it, the angle asked for, the scale, the runs'
    // angles expected); ANSI31 is lines 1/8 inch apart
    let cases: [(&str, f64, f64, f64, Vec<f64>); 4] = [
        ("steel", 2.5, 30.0, 1.6, vec![30.0]),
        ("cross", 2.5, 10.0, 1.0, vec![10.0, 100.0]),
        ("ansi31", 25.4 / 8.0, 160.0, 0.5, vec![160.0]),
        ("plywood", 2.0, 0.0, 3.0, vec![0.0, 90.0]),
    ];
    let field = square(100.0, (3.3, -7.1));
    for (key, base, angle, scale, runs) in cases {
        let h = adjusted(&pattern(key).unwrap(), Some(angle), scale);
        let lines = hatch_lines(std::slice::from_ref(&field), &h);
        assert!(!lines.is_empty(), "{key}");
        // every line lies at one of the runs' angles
        for (a, b) in &lines {
            let got = angle_of(*a, *b);
            assert!(
                runs.iter().any(|r| same_angle(got, *r)),
                "{key}: a line at {got} degrees, wanted one of {runs:?}"
            );
        }
        let spacing = base * scale;
        for r in &runs {
            let o = offsets(&lines, *r);
            assert!(o.len() > 10, "{key} {r}: {} lines", o.len());
            for g in gaps(&o) {
                assert!(
                    (g - spacing).abs() < 1e-9,
                    "{key} {r}: gap {g}, wanted {spacing}"
                );
            }
            // the lines of one run cover the square: their total length times the spacing is its
            // area, give or take half a spacing round the edge
            let length: f64 = lines
                .iter()
                .filter(|(a, b)| same_angle(angle_of(*a, *b), *r))
                .map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1))
                .sum();
            let area = length * spacing;
            assert!(
                (area - 10_000.0).abs() < 400.0 * spacing,
                "{key} {r}: covers {area}"
            );
        }
    }
}

#[test]
fn dots_lie_on_a_grid_one_spacing_apart_inside_the_face() {
    let h = adjusted(&pattern("dots").unwrap(), Some(0.0), 1.5);
    let field = square(30.0, (0.0, 0.0));
    let dots = dot_points(std::slice::from_ref(&field), &h);
    // spacing 2 x 1.5 = 3: rows at y = -12, -9, ... 15 inside the square and dots at the same xs
    assert!(!dots.is_empty());
    for d in &dots {
        assert!(
            d.0.abs() <= 15.0 + 1e-9 && d.1.abs() <= 15.0 + 1e-9,
            "{d:?}"
        );
        assert!(((d.0 / 3.0) - (d.0 / 3.0).round()).abs() < 1e-9, "{d:?}");
        assert!(((d.1 / 3.0) - (d.1 / 3.0).round()).abs() < 1e-9, "{d:?}");
    }
    // a grid 3 apart over a 30 x 30 square: 10 or 11 to a row
    let row: Vec<&P> = dots.iter().filter(|d| d.1.abs() < 1e-9).collect();
    assert!((10..=11).contains(&row.len()), "{}", row.len());
}

#[test]
fn a_ring_beside_a_block_is_two_regions_and_the_ring_keeps_its_hole_unhatched() {
    let mut hole = square(10.0, (40.0, 0.0));
    hole.reverse();
    let r = regions(&[square(20.0, (40.0, 0.0)), hole, square(20.0, (0.0, 0.0))]);
    assert_eq!(r.len(), 2);
    // numbered from the left: the block first, the ring second
    assert_eq!(r[0].len(), 1);
    assert_eq!(r[1].len(), 2);
    let lines = hatch_lines(&r[1], &pattern("steel").unwrap());
    // no line passes through the hole: no point of a line strictly inside it
    for (a, b) in &lines {
        for k in 0..=20 {
            let t = f64::from(k) / 20.0;
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            assert!(
                !((p.0 - 40.0).abs() < 4.99 && p.1.abs() < 4.99),
                "a hatch line through the hole at {p:?}"
            );
        }
    }
}

// ------------------------------------------------------------------ through the commands

struct Bench {
    r: CommandRegistry,
    s: Session,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir: PathBuf =
            std::env::temp_dir().join(format!("sf-hatchedges-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir);
        Bench { r, s }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn fails(&mut self, name: &str, args: Value, says: &str) {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(false), "{name}: {v}");
        assert!(v.to_string().contains(says), "{name}: {v}");
    }

    fn scene(&mut self) -> Scene {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }

    fn view_rect(&mut self, id: i64) -> (f64, f64, f64, f64) {
        let views = self.ok("drawing.info", json!({}))["sheets"][0]["views"].clone();
        let v = views
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == json!(id))
            .unwrap()
            .clone();
        let (x, y) = (v["at"][0].as_f64().unwrap(), v["at"][1].as_f64().unwrap());
        let (w, h) = (
            v["size"]["width"].as_f64().unwrap(),
            v["size"]["height"].as_f64().unwrap(),
        );
        (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
    }

    /// A block 60 x 20 x 20 with a hole 10 across straight through it at its middle, saved.
    fn holed_block(&mut self, file: &str) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 20, "c": 20}),
        );
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [30.0, 10.0], "radius": 5.0}),
        );
        self.ok(
            "feature.add_hole",
            json!({"sketch_id": sk, "diameter": 10.0}),
        );
        self.ok("document.save", json!({"path": file, "overwrite": true}));
    }
}

/// The hatch lines painted inside a rectangle of the sheet: thin straight lines with the hatch pen.
fn hatch_in(scene: &Scene, r: (f64, f64, f64, f64)) -> Vec<(P, P)> {
    let inside =
        |p: P| p.0 >= r.0 - 1e-6 && p.0 <= r.2 + 1e-6 && p.1 >= r.1 - 1e-6 && p.1 <= r.3 + 1e-6;
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line { a, b, pen }
                if (pen.width - 0.18).abs() < 1e-9 && inside(*a) && inside(*b) =>
            {
                Some((*a, *b))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_section_is_hatched_at_the_angle_and_spacing_asked_for_and_each_region_can_have_its_own() {
    let mut b = Bench::new("hatch");
    b.holed_block("block.sforge");
    b.ok("drawing.new", json!({"title": "Block", "size": "A3"}));
    let top = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "top", "scale": 1, "at": [120, 200]}),
    )["view"]
        .as_i64()
        .unwrap();
    // cut along the block's length through the hole: two pieces 25 x 20 either side of it
    let sec = b.ok(
        "drawing.add_view",
        json!({"kind": "section", "parent": top, "at": [120, 90]}),
    )["view"]
        .as_i64()
        .unwrap();

    let r = b.ok(
        "drawing.set_hatch",
        json!({"view": sec, "pattern": "cross", "angle": 30, "scale": 2}),
    );
    let regions = r["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 2, "{r}");
    for g in regions {
        assert_eq!(g["angles"], json!([30.0, 120.0]), "{g}");
        assert!((g["spacing"].as_f64().unwrap() - 5.0).abs() < 1e-12, "{g}");
    }
    // on the painted sheet: every hatch line at 30 or 120 degrees, neighbours 2.5 x 2 = 5 apart
    let rect = b.view_rect(sec);
    let lines = hatch_in(&b.scene(), rect);
    assert!(lines.len() > 10, "{}", lines.len());
    for (p, q) in &lines {
        let a = angle_of(*p, *q);
        assert!(same_angle(a, 30.0) || same_angle(a, 120.0), "{a}");
    }
    for run in [30.0, 120.0] {
        let o = offsets(&lines, run);
        for g in gaps(&o) {
            // (two pieces: a gap may span the hole, a whole number of spacings)
            let k = (g / 5.0).round();
            assert!(k >= 1.0 && (g - 5.0 * k).abs() < 1e-6, "{run}: gap {g}");
        }
        // two pieces of 25 x 20: 1000 square millimetres together, give or take the edges
        let length: f64 = lines
            .iter()
            .filter(|(a, b)| same_angle(angle_of(*a, *b), run))
            .map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1))
            .sum();
        assert!(
            (length * 5.0 - 1000.0).abs() < 400.0,
            "{run}: {}",
            length * 5.0
        );
    }

    // the right-hand piece gets its own: steel at 135 degrees; the left keeps the cross-hatch
    let r = b.ok(
        "drawing.set_hatch",
        json!({"view": sec, "region": 2, "pattern": "steel", "angle": 135}),
    );
    assert_eq!(r["regions"][0]["angles"], json!([30.0, 120.0]), "{r}");
    assert_eq!(r["regions"][1]["pattern"], "steel");
    assert_eq!(r["regions"][1]["angles"], json!([135.0]));
    // (the view's scale of 2 still spreads it: 2.5 x 2)
    assert!((r["regions"][1]["spacing"].as_f64().unwrap() - 5.0).abs() < 1e-12);

    // start again and let neighbours differ by themselves
    let r = b.ok(
        "drawing.set_hatch",
        json!({"view": sec, "reset": true, "pattern": "steel", "alternate": true}),
    );
    assert_eq!(r["regions"][0]["angles"], json!([45.0]), "{r}");
    assert_eq!(r["regions"][1]["angles"], json!([135.0]), "{r}");
    let lines = hatch_in(&b.scene(), rect);
    let left: Vec<f64> = lines
        .iter()
        .filter(|(a, b)| a.0.max(b.0) < (rect.0 + rect.2) / 2.0)
        .map(|(a, b)| angle_of(*a, *b))
        .collect();
    let right: Vec<f64> = lines
        .iter()
        .filter(|(a, b)| a.0.min(b.0) > (rect.0 + rect.2) / 2.0)
        .map(|(a, b)| angle_of(*a, *b))
        .collect();
    assert!(!left.is_empty() && !right.is_empty());
    assert!(left.iter().all(|a| same_angle(*a, 45.0)), "{left:?}");
    assert!(right.iter().all(|a| same_angle(*a, 135.0)), "{right:?}");

    // dots: round blots, no lines
    let r = b.ok(
        "drawing.set_hatch",
        json!({"view": sec, "reset": true, "pattern": "dots"}),
    );
    assert!(r["regions"][0]["dots"].as_u64().unwrap() > 10, "{r}");
    assert_eq!(r["regions"][0]["lines"], 0);
    let s = b.scene();
    assert!(hatch_in(&s, rect).is_empty());
    assert!(
        s.items
            .iter()
            .any(|i| matches!(i, Item::Ellipse { brush: Some(_), .. }))
    );

    // the list of patterns has the new ones
    let list = b.ok("drawing.hatch_patterns", json!({}));
    let keys: Vec<&str> = list["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["key"].as_str().unwrap())
        .collect();
    for k in ["steel", "ansi31", "cross", "dots", "solid"] {
        assert!(keys.contains(&k), "{keys:?}");
    }

    // what is refused, and why
    b.fails(
        "drawing.set_hatch",
        json!({"view": sec, "pattern": "zigzag"}),
        "no hatch pattern",
    );
    b.fails(
        "drawing.set_hatch",
        json!({"view": sec, "scale": 50}),
        "must lie from",
    );
    b.fails(
        "drawing.set_hatch",
        json!({"view": sec, "region": 3, "angle": 0}),
        "no region 3",
    );
    b.fails(
        "drawing.set_hatch",
        json!({"view": top, "angle": 0}),
        "cuts nothing",
    );
}

/// The paths of a view's rectangle drawn with a pen this wide, and how many of them are dashed.
fn paths_in(scene: &Scene, r: (f64, f64, f64, f64), width: f64) -> (usize, usize) {
    let inside =
        |p: &P| p.0 >= r.0 - 0.5 && p.0 <= r.2 + 0.5 && p.1 >= r.1 - 0.5 && p.1 <= r.3 + 0.5;
    let mut n = (0, 0);
    for i in &scene.items {
        if let Item::Path { points, pen, .. } = i
            && (pen.width - width).abs() < 1e-9
            && points.iter().all(inside)
        {
            n.0 += 1;
            if !pen.dash.is_empty() {
                n.1 += 1;
            }
        }
    }
    n
}

#[test]
fn tangent_and_hidden_edges_are_drawn_the_way_the_view_asks() {
    let mut b = Bench::new("edges");
    // a block with its upper right edge rounded: the round meets the top and the side smoothly
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 14}),
    );
    b.ok(
        "feature.add_fillet",
        json!({"radius": 4.0, "edges": [{"near": [40.0, 20.0, 14.0]}]}),
    );
    b.ok(
        "document.save",
        json!({"path": "round.sforge", "overwrite": true}),
    );
    b.ok("drawing.new", json!({"title": "Round", "size": "A3"}));
    let iso = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "round.sforge", "orientation": "iso", "scale": 1, "at": [200, 150], "display": "visible"}),
    )["view"]
        .as_i64()
        .unwrap();
    let rect = b.view_rect(iso);

    // as it comes: none, as drawings always were
    let r = b.ok("drawing.set_edges", json!({"view": iso}));
    assert_eq!(r["tangent"], "off");
    assert_eq!(r["drawn"]["tangent"], 0);
    let (none_thin, _) = paths_in(&b.scene(), rect, 0.18);
    // thin, solid: the view is drawn again with them
    let r = b.ok("drawing.set_edges", json!({"view": iso, "tangent": "thin"}));
    let tangent = r["drawn"]["tangent"].as_u64().unwrap() as usize;
    assert!(tangent >= 2, "{r}");
    let (thin, thin_dashed) = paths_in(&b.scene(), rect, 0.18);
    assert!(thin >= tangent && thin_dashed == 0, "{thin} {thin_dashed}");
    assert_eq!(thin, none_thin + tangent);
    let (seen, _) = paths_in(&b.scene(), rect, 0.5);

    // dashed: the same lines, thin and dashed
    b.ok(
        "drawing.set_edges",
        json!({"view": iso, "tangent": "dashed"}),
    );
    let (t, d) = paths_in(&b.scene(), rect, 0.18);
    assert_eq!((t, d), (thin, tangent));

    // shown as seen edges: the visible pen gains them
    b.ok(
        "drawing.set_edges",
        json!({"view": iso, "tangent": "shown"}),
    );
    assert_eq!(paths_in(&b.scene(), rect, 0.5).0, seen + tangent);
    assert_eq!(paths_in(&b.scene(), rect, 0.18).0, thin - tangent);

    // off: gone
    let r = b.ok("drawing.set_edges", json!({"view": iso, "tangent": "off"}));
    assert_eq!(r["drawn"]["tangent"], 0);
    assert_eq!(paths_in(&b.scene(), rect, 0.18).0, thin - tangent);
    assert_eq!(paths_in(&b.scene(), rect, 0.5).0, seen);

    // hidden edges: none at first, dashed with the hidden pen when asked, none again when off
    let r = b.ok(
        "drawing.set_edges",
        json!({"view": iso, "hidden": "dashed"}),
    );
    assert_eq!(r["display"], "hidden");
    let hidden = r["drawn"]["hidden"].as_u64().unwrap() as usize;
    assert!(hidden >= 3, "{r}");
    let (h, hd) = paths_in(&b.scene(), rect, 0.25);
    assert_eq!((h, hd), (hidden, hidden));
    let r = b.ok("drawing.set_edges", json!({"view": iso, "hidden": "off"}));
    assert_eq!(r["display"], "visible");
    assert_eq!(r["drawn"]["hidden"], 0);
    assert_eq!(paths_in(&b.scene(), rect, 0.25).0, 0);

    b.fails(
        "drawing.set_edges",
        json!({"view": iso, "tangent": "wavy"}),
        "`tangent` is one of",
    );
    b.fails(
        "drawing.set_edges",
        json!({"view": iso, "hidden": "ghost"}),
        "`hidden` is one of",
    );
}

#[test]
fn a_shaft_thread_is_drawn_at_its_minor_diameter_and_can_be_left_out() {
    let mut b = Bench::new("shaft");
    // a shaft 10 across and 30 long standing on the origin, M10 on its round face, noted only
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5.0, "b": 30}),
    );
    b.ok(
        "feature.add_thread",
        json!({"face": {"where": {"type": "cylinder"}}, "standard": "M10", "length": 15}),
    );
    b.ok(
        "document.save",
        json!({"path": "shaft.sforge", "overwrite": true}),
    );
    b.ok("drawing.new", json!({"title": "Shaft", "size": "A3"}));
    let front = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "shaft.sforge", "orientation": "front", "scale": 1, "at": [150, 150]}),
    )["view"]
        .as_i64()
        .unwrap();
    // M10 coarse has a pitch of 1.5; the basic profile's fundamental triangle is H = sqrt3/2 P
    // high and the minor diameter lies 5/8 H in from the crest on each side
    let (d, p) = (10.0_f64, 1.5_f64);
    let h = 3.0_f64.sqrt() / 2.0 * p;
    let minor = d - 2.0 * 5.0 / 8.0 * h;
    let rect = b.view_rect(front);
    let axis = (rect.0 + rect.2) / 2.0;
    // from the side: two thin lines along the axis, 15 long, at the minor diameter
    let along: Vec<f64> = b
        .scene()
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path { points, pen, .. }
                if (pen.width - 0.18).abs() < 1e-9
                    && points.len() == 2
                    && (points[0].0 - points[1].0).abs() < 1e-6
                    && ((points[0].1 - points[1].1).abs() - 15.0).abs() < 1e-6 =>
            {
                Some(points[0].0)
            }
            _ => None,
        })
        .collect();
    assert_eq!(along.len(), 2, "{along:?}");
    let mut x: Vec<f64> = along.iter().map(|x| x - axis).collect();
    x.sort_by(f64::total_cmp);
    assert!(
        (x[0] + minor / 2.0).abs() < 1e-3,
        "{x:?} vs {}",
        minor / 2.0
    );
    assert!(
        (x[1] - minor / 2.0).abs() < 1e-3,
        "{x:?} vs {}",
        minor / 2.0
    );

    // and the view can leave its threads out
    let r = b.ok(
        "drawing.set_edges",
        json!({"view": front, "threads": false}),
    );
    assert_eq!(r["drawn"]["thread"], 0);
    let left = b.scene().items.iter().any(|i| {
        matches!(i, Item::Path { points, pen, .. }
        if (pen.width - 0.18).abs() < 1e-9 && points.len() == 2
            && ((points[0].1 - points[1].1).abs() - 15.0).abs() < 1e-6)
    });
    assert!(!left, "a thread line is still drawn");
    // (the line across where the thread ends is drawn as a seen edge, not counted as thread)
    let r = b.ok("drawing.set_edges", json!({"view": front, "threads": true}));
    assert_eq!(r["drawn"]["thread"], 2, "{r}");
}
